//! A model router that learns which model to use for each kind of task, and
//! re-routes when a provider degrades.
//!
//! Run it with `cargo run --release --example router`.
//!
//! Most applications pick a model per task once, in a config file, and keep
//! it until someone edits the file. This router keeps its choice in a
//! servo-mind store instead. The job is the kind of task, the tile's payload
//! is the model, and the outcome is whether the output passed the grader.
//!
//! Two things follow that a config file cannot do. When a provider degrades,
//! the failing model's record turns and it loses rank, so traffic moves to
//! the next-best model on its own. When the provider recovers, the router's
//! catalog probe gives it a clean record, and it earns the traffic back.
//!
//! The loop is the one every deployment of this crate runs:
//!
//! ```text
//! choose a tile  ->  use it  ->  record the outcome  ->  (housekeeping)
//! ```
//!
//! Two details of the wiring matter for any deployment:
//!
//! * **A tick is how fast the store lets go of its past.** Every event is a
//!   tick, and evidence evaporates by `1 - retention` per tick. Each request
//!   records one outcome, so at the default retention of 0.99 a model's rank
//!   is decided by roughly its last hundred requests, however many successes
//!   it had before that. A store that sees idle time calls
//!   [`advance`](servo_mind::Store::advance) so that time passes then too.
//! * **Everything the application actually did goes through the store.** When
//!   no active tile does the job, the router re-admits its catalog for that
//!   job and chooses again, so the fallback's outcomes are recorded too. A
//!   fallback that bypasses the store is a blind spot that never fills.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{
    AgentId, Candidate, FeedbackProcessor, Params, ProbeTarget, Rng, ScopeId, Servo, Store, Tile,
};
use {criterion as _, proptest as _, serde_json as _};

/// The models on the catalog, most expensive first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Model {
    Frontier,
    Mid,
    Small,
}

impl Model {
    const ALL: [Model; 3] = [Model::Frontier, Model::Mid, Model::Small];

    fn name(self) -> &'static str {
        match self {
            Self::Frontier => "frontier",
            Self::Mid => "mid",
            Self::Small => "small",
        }
    }

    /// What one request costs, in dollars.
    fn cost(self) -> f64 {
        match self {
            Self::Frontier => 0.090,
            Self::Mid => 0.012,
            Self::Small => 0.001,
        }
    }
}

/// The kinds of task the assistant is asked to do.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Task {
    Summarize,
    Refactor,
    ExplainError,
    WriteTests,
}

impl Task {
    const ALL: [Task; 4] = [
        Task::Summarize,
        Task::Refactor,
        Task::ExplainError,
        Task::WriteTests,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Summarize => "summarize",
            Self::Refactor => "refactor",
            Self::ExplainError => "explain-error",
            Self::WriteTests => "write-tests",
        }
    }
}

/// How often a model's output passes the grader for a task when every
/// provider is healthy. The frontier model is the best at everything, which
/// is why "always use the frontier model" looks like a fine policy.
fn quality(task: Task, model: Model) -> f64 {
    match (task, model) {
        (Task::Summarize, Model::Frontier) => 0.93,
        (Task::Summarize, Model::Mid) => 0.86,
        (Task::Summarize, Model::Small) => 0.61,
        (Task::Refactor, Model::Frontier) => 0.91,
        (Task::Refactor, Model::Mid) => 0.72,
        (Task::Refactor, Model::Small) => 0.33,
        (Task::ExplainError, Model::Frontier) => 0.90,
        (Task::ExplainError, Model::Mid) => 0.81,
        (Task::ExplainError, Model::Small) => 0.56,
        (Task::WriteTests, Model::Frontier) => 0.92,
        (Task::WriteTests, Model::Mid) => 0.76,
        (Task::WriteTests, Model::Small) => 0.41,
    }
}

/// The frontier provider's pass rate while it is degraded: outputs arrive
/// truncated most of the time.
const DEGRADED_QUALITY: f64 = 0.14;

/// The hidden world: a grader behind a coin.
struct World {
    rng: Rng,
    frontier_degraded: bool,
}

impl World {
    fn passes(&mut self, task: Task, model: Model) -> bool {
        let rate = match model {
            Model::Frontier if self.frontier_degraded => DEGRADED_QUALITY,
            _ => quality(task, model),
        };
        self.rng.next_f64() < rate
    }
}

/// Requests served in the run, and when the provider degrades and recovers.
const REQUESTS: usize = 6000;
const DEGRADES_AT: usize = 2000;
const RECOVERS_AT: usize = 4000;

/// How many requests between housekeeping runs: a servo cycle (which sweeps)
/// and a catalog probe.
const HOUSEKEEPING: usize = 100;

/// What happened during one phase of the run.
#[derive(Clone, Copy, Default)]
struct Phase {
    passed: usize,
    requests: usize,
    cost: f64,
}

impl Phase {
    fn rate(&self) -> f64 {
        if self.requests == 0 {
            return 0.0;
        }
        self.passed as f64 / self.requests as f64
    }
}

/// What a router did over the whole run.
#[derive(Clone, Copy, Default)]
struct Report {
    before: Phase,
    during: Phase,
    after: Phase,
    final_retention: f64,
    final_explore_rate: f64,
    adjusted_epochs: usize,
}

impl Report {
    fn phase(&mut self, request: usize) -> &mut Phase {
        if request < DEGRADES_AT {
            &mut self.before
        } else if request < RECOVERS_AT {
            &mut self.during
        } else {
            &mut self.after
        }
    }

    fn total(&self) -> Phase {
        let mut total = self.before;
        total.passed += self.during.passed + self.after.passed;
        total.requests += self.during.requests + self.after.requests;
        total.cost += self.during.cost + self.after.cost;
        total
    }
}

/// A router backed by a store: the part a real application would embed.
struct Router {
    store: Store<Model>,
    servo: Servo,
    rng: Rng,
    root: ScopeId,
    agent: AgentId,
    /// Models the sweep discredited, with the request they went out on.
    cooling: Vec<(Task, Model, usize)>,
}

/// How long a discredited model stays out of the catalog before the router is
/// willing to try it again.
const COOLDOWN: usize = 500;

impl Router {
    fn new() -> Self {
        // The servo's retention range is how fast the router is willing to
        // change its mind. The default range lets a healthy store remember a
        // thousand ticks; this router would rather re-rank a model on its last
        // hundred requests, so it caps retention at the default, 0.99.
        let processor = FeedbackProcessor::default().with_retention_range([0.95, 0.99]);
        let mut store = Store::new(Params::default()).expect("default parameters are valid");
        let root = store.root_scope();
        let agent = store.agent("router");
        let mut router = Self {
            store,
            servo: Servo::new(processor),
            rng: Rng::seed(11),
            root,
            agent,
            cooling: Vec::new(),
        };
        for task in Task::ALL {
            router.seed(task, 0);
        }
        router
    }

    /// Registers the catalog models that are not cooling as candidates for
    /// `task`.
    ///
    /// The first few tiles for a job are admitted without a disproof; after
    /// that a new tile has to name the tile it beats. A model the sweep
    /// removed comes back through the rediscovery route, with a clean record.
    ///
    /// A model the sweep discredited recently is left out. Re-admitting it at
    /// once would hand it the traffic back on the strength of that clean
    /// record, before it has had any time to change; the store reports what
    /// failed, and keeping it out for a while is the router's decision.
    fn seed(&mut self, task: Task, request: usize) {
        for model in Model::ALL {
            let cooling = self
                .cooling
                .iter()
                .any(|(cooled, m, at)| *cooled == task && *m == model && request - *at < COOLDOWN);
            if cooling {
                continue;
            }
            self.store
                .admit(Candidate::new(task.name(), self.root, self.agent, model))
                .expect("valid identifiers");
        }
    }

    /// Serves one request: choose through the store, use the model, and record
    /// what happened.
    fn serve(&mut self, task: Task, world: &mut World, request: usize) -> (Model, bool) {
        let mut tile = self
            .store
            .choose(task.name(), self.root, &mut self.rng)
            .map(Tile::id);
        // Nothing active does the job: refill it from the catalog and choose
        // again, so the model that actually serves the request is a tile whose
        // outcome will be recorded.
        if tile.is_none() {
            self.seed(task, request);
            tile = self
                .store
                .choose(task.name(), self.root, &mut self.rng)
                .map(Tile::id);
        }
        let model = tile.map_or(Model::Mid, |tile| {
            *self.store.get(tile).expect("chosen").payload()
        });
        let passed = world.passes(task, model);
        if let Some(tile) = tile {
            self.store
                .record_outcome(tile, passed)
                .expect("the chosen tile is active");
        }
        (model, passed)
    }

    /// Housekeeping: the servo reads the recent outcomes and sweeps, then the
    /// router answers the store's blind spots from its catalog.
    ///
    /// The sweep removes models that are not being used, and sooner or later
    /// a job is down to one model. The store reports each such job as an
    /// [`Uncontested`](ProbeTarget::Uncontested) blind spot: a job with no
    /// alternative. The catalog is the router's answer. One more task is
    /// re-seeded at random each time, so a model whose cooldown has passed is
    /// tried again; that is how the router notices a provider has recovered.
    fn maintain(&mut self, request: usize) -> usize {
        let cycle = self.servo.cycle(&mut self.store).expect("valid parameters");
        let moved = cycle.adjustments.len();
        for tile in cycle.swept.discredited() {
            if let Some(tile) = self.store.get(*tile)
                && let Some(task) = Task::ALL.into_iter().find(|task| task.name() == tile.job())
            {
                self.cooling.push((task, *tile.payload(), request));
            }
        }
        self.cooling.retain(|(_, _, at)| request - *at < COOLDOWN);

        let uncontested: Vec<String> = self
            .store
            .blind_spots()
            .into_iter()
            .filter_map(|spot| match spot.target {
                ProbeTarget::Uncontested { job, .. } => Some(job),
                _ => None,
            })
            .collect();
        for job in uncontested {
            if let Some(task) = Task::ALL.into_iter().find(|task| task.name() == job) {
                self.seed(task, request);
            }
        }
        let task = Task::ALL[self
            .rng
            .next_index(Task::ALL.len())
            .expect("tasks is non-zero")];
        self.seed(task, request);
        moved
    }
}

/// Runs the traffic through one router.
///
/// `adaptive` is false for the baseline that always sends every task to the
/// frontier model, and true for the router backed by a store.
fn run(adaptive: bool) -> (Report, Store<Model>) {
    let mut router = adaptive.then(Router::new);
    let mut world = World {
        rng: Rng::seed(7),
        frontier_degraded: false,
    };
    let mut report = Report::default();

    for request in 0..REQUESTS {
        world.frontier_degraded = (DEGRADES_AT..RECOVERS_AT).contains(&request);
        let task = Task::ALL[request % Task::ALL.len()];

        let (model, passed) = match &mut router {
            Some(router) => router.serve(task, &mut world, request),
            None => (Model::Frontier, world.passes(task, Model::Frontier)),
        };

        let phase = report.phase(request);
        phase.requests += 1;
        phase.cost += model.cost();
        if passed {
            phase.passed += 1;
        }

        if let Some(router) = &mut router
            && request % HOUSEKEEPING == HOUSEKEEPING - 1
        {
            report.adjusted_epochs += usize::from(router.maintain(request) > 0);
        }
    }

    if let Some(router) = router {
        report.final_retention = router.store.params().retention;
        report.final_explore_rate = router.store.params().explore_rate;
        return (report, router.store);
    }
    (report, Store::default())
}

fn percent(value: f64) -> String {
    format!("{:>3.0}%", value * 100.0)
}

fn dollars(value: f64) -> String {
    format!("${value:>6.2}")
}

fn main() {
    println!(
        "Model router: {} task kinds x {} models, {REQUESTS} requests.",
        Task::ALL.len(),
        Model::ALL.len()
    );
    println!(
        "The frontier provider degrades from request {DEGRADES_AT} and recovers at {RECOVERS_AT}."
    );
    println!();

    let (fixed, _) = run(false);
    let (learned, store) = run(true);

    println!(
        "{:<18}{:>10}{:>9}{:>9}{:>9}{:>16}",
        "Router", "accepted", "before", "during", "after", "cost / 1k req"
    );
    for (name, report) in [("always frontier", &fixed), ("servo-mind", &learned)] {
        let total = report.total();
        println!(
            "{:<18}{:>10}{:>9}{:>9}{:>9}{:>16}",
            name,
            percent(total.rate()),
            percent(report.before.rate()),
            percent(report.during.rate()),
            percent(report.after.rate()),
            dollars(total.cost * 1000.0 / REQUESTS as f64)
        );
    }
    println!();
    println!(
        "The servo moved the store's parameters in {} of {} cycles, ending at retention {:.3} and exploration {:.1}%.",
        learned.adjusted_epochs,
        REQUESTS / HOUSEKEEPING,
        learned.final_retention,
        learned.final_explore_rate * 100.0
    );

    println!();
    println!("Routing table at the end of the run (task -> strongest model, raw record):");
    for task in Task::ALL {
        match store.best(task.name(), store.root_scope()) {
            Some(tile) => println!(
                "  {:<14} -> {:<9} {} wins, {} losses",
                task.name(),
                tile.payload().name(),
                tile.wins(),
                tile.losses()
            ),
            None => println!("  {:<14} -> (nothing active)", task.name()),
        }
    }
}
