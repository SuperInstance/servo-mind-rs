//! Shared machinery for the `sim_*` examples: a small deterministic world.
//!
//! The simulations compare store policies on a toy problem so the comparison
//! is exact and repeatable. The world is a set of **arms**: actions with
//! hidden success rates. A policy picks an arm through the store (by job
//! name), observes whether it worked, and records the outcome. Each
//! simulation then asks which policy ends up relying on the best arms, how
//! fast, and how well it copes when the world changes underneath it.
//!
//! Everything is seeded, so a given simulation prints the same numbers on
//! every machine.

#![allow(dead_code)]

use servo_mind::{AgentId, Candidate, Params, Rng, ScopeId, Store, TileId};

/// A toy world: actions with hidden success rates that can change over time.
pub(crate) struct World {
    rates: Vec<f64>,
    rng: Rng,
    drift_at: Option<(u64, Vec<f64>)>,
}

impl World {
    /// A world whose arm `i` succeeds with probability `rates[i]`.
    pub(crate) fn new(rates: &[f64], seed: u64) -> Self {
        Self {
            rates: rates.to_vec(),
            rng: Rng::seed(seed),
            drift_at: None,
        }
    }

    /// After `at` uses, the hidden rates become `rates`, in place.
    pub(crate) fn with_drift(mut self, at: u64, rates: &[f64]) -> Self {
        self.drift_at = Some((at, rates.to_vec()));
        self
    }

    pub(crate) fn arms(&self) -> usize {
        self.rates.len()
    }

    /// The best hidden success rate right now.
    pub(crate) fn best_rate(&self) -> f64 {
        self.rates.iter().copied().fold(0.0, f64::max)
    }

    /// The hidden success rate of one arm right now.
    pub(crate) fn rate(&self, arm: usize) -> f64 {
        self.rates[arm]
    }

    /// Rolls the die for one use of `arm`, applying any scheduled drift first.
    pub(crate) fn use_arm(&mut self, arm: usize, uses: u64) -> bool {
        if let Some((at, rates)) = &self.drift_at
            && uses == *at
        {
            self.rates.clone_from(rates);
        }
        self.rng.next_f64() < self.rates[arm]
    }
}

/// A running tally of what happened to a policy, with a measurement window.
#[derive(Clone, Debug)]
pub(crate) struct Tally {
    successes: u64,
    uses: u64,
    /// Successes and uses inside the current window, and the window's length.
    window: (u64, u64, u64),
}

impl Tally {
    pub(crate) fn new() -> Self {
        Self {
            successes: 0,
            uses: 0,
            window: (0, 0, 0),
        }
    }

    pub(crate) fn record(&mut self, success: bool) {
        self.uses += 1;
        if success {
            self.successes += 1;
        }
        if self.window.1 < self.window.2 {
            self.window.1 += 1;
            if success {
                self.window.0 += 1;
            }
        }
    }

    /// Starts a fresh measurement window of `len` uses, for example right
    /// after a drift. Later uses are not counted in it.
    pub(crate) fn reset_window(&mut self, len: u64) {
        self.window = (0, 0, len);
    }

    /// The success rate over the window, or `0.0` if there was no window.
    pub(crate) fn window_rate(&self) -> f64 {
        if self.window.2 == 0 {
            return 0.0;
        }
        self.window.0 as f64 / self.window.2 as f64
    }

    pub(crate) fn overall(&self) -> f64 {
        if self.uses == 0 {
            0.0
        } else {
            self.successes as f64 / self.uses as f64
        }
    }
}

/// Formats a rate as a percentage.
pub(crate) fn pct(value: f64) -> String {
    format!("{:>3.0}%", value * 100.0)
}

/// Builds a store seeded with one tile per arm, all for the same job, so the
/// job's candidates are exactly the arms.
pub(crate) fn seeded_store(arms: usize, params: Params) -> Store<usize> {
    let mut store = Store::new(params).expect("simulation parameters are valid");
    let root = store.root_scope();
    let agent = store.agent("sim");
    for arm in 0..arms {
        store
            .admit(Candidate::new("choose-arm", root, agent, arm))
            .expect("valid ids");
    }
    store
}

/// Finds the active tile for `arm`, re-admitting one if the sweep took it.
///
/// A swept arm is not gone for good: a policy that tries it again has
/// rediscovered it, which is a vacancy the gate fills.
pub(crate) fn tile_for(
    store: &mut Store<usize>,
    scope: ScopeId,
    agent: AgentId,
    arm: usize,
) -> TileId {
    if let Some(tile) = store
        .candidates("choose-arm", scope)
        .into_iter()
        .find(|tile| *tile.payload() == arm)
    {
        return tile.id();
    }
    store
        .admit(Candidate::new("choose-arm", scope, agent, arm))
        .expect("valid ids")
        .id()
        .expect("a swept or missing arm is admitted")
}

/// The arm an ordinary user would rely on: the strongest active candidate.
pub(crate) fn greedy_arm(store: &Store<usize>, scope: ScopeId) -> Option<usize> {
    store.best("choose-arm", scope).map(|tile| *tile.payload())
}

/// The policy every simulation uses: with probability `explore` pick an arm
/// at random, otherwise the strongest one.
pub(crate) fn pick(
    store: &mut Store<usize>,
    rng: &mut Rng,
    scope: ScopeId,
    arms: usize,
    explore: f64,
) -> usize {
    let agent = store.agent("sim");
    let chosen = if rng.next_f64() < explore {
        rng.next_index(arms).expect("arms is non-zero")
    } else {
        greedy_arm(store, scope).unwrap_or_else(|| rng.next_index(arms).expect("arms is non-zero"))
    };
    tile_for(store, scope, agent, chosen);
    chosen
}

/// How many uses after a drift the recovery rate is measured over.
pub(crate) const RECOVERY_WINDOW: u64 = 400;

/// How many active tiles in the store are for arms whose true rate is below
/// `threshold`: the stale knowledge a policy is still holding.
pub(crate) fn stale_knowledge(
    store: &Store<usize>,
    scope: ScopeId,
    world: &World,
    threshold: f64,
) -> usize {
    store
        .candidates("choose-arm", scope)
        .into_iter()
        .filter(|tile| world.rate(*tile.payload()) < threshold)
        .count()
}

/// What a simulation measures about one policy.
#[derive(Clone, Debug)]
pub(crate) struct Outcome {
    pub(crate) overall: f64,
    pub(crate) before_drift: f64,
    pub(crate) after_drift: f64,
    pub(crate) active: usize,
    pub(crate) stale: usize,
    pub(crate) final_retention: f64,
}

/// Runs one policy over `uses` uses and measures it.
///
/// `prepare` is called every 50 uses with the store; it is where a policy
/// sweeps, runs the servo, or does nothing. `drift` is the use at which the
/// world changes, if it does.
// A simulation harness legitimately takes one argument per policy knob.
#[allow(clippy::too_many_arguments)]
pub(crate) fn simulate(
    mut world: World,
    params: Params,
    explore: f64,
    uses: u64,
    drift: Option<u64>,
    stale_threshold: f64,
    records_outcomes: bool,
    mut prepare: impl FnMut(&mut Store<usize>),
) -> Outcome {
    let arms = world.arms();
    let scope = Store::<usize>::new(params.clone())
        .expect("valid")
        .root_scope();
    let mut store = seeded_store(arms, params);
    let agent = store.agent("sim");
    let mut rng = Rng::seed(99);
    let mut tally = Tally::new();
    let mut before_drift = 0.0;
    for used in 0..uses {
        if Some(used) == drift {
            before_drift = tally.overall();
            tally.reset_window(RECOVERY_WINDOW);
        }
        let arm = pick(&mut store, &mut rng, scope, arms, explore);
        let success = world.use_arm(arm, used);
        if records_outcomes {
            let tile = tile_for(&mut store, scope, agent, arm);
            store.record_outcome(tile, success).expect("active");
        }
        tally.record(success);
        if used % 50 == 49 {
            prepare(&mut store);
        }
    }
    Outcome {
        overall: tally.overall(),
        before_drift,
        after_drift: tally.window_rate(),
        active: store.active_count(),
        stale: stale_knowledge(&store, scope, &world, stale_threshold),
        final_retention: store.params().retention,
    }
}
