//! A fleet of three agents that share what works.
//!
//! Run it with `cargo run --release --example fleet_exchange`.
//!
//! One agent has been doing two kinds of task, and has learned which model
//! is better at each. The other two have only ever done one of them. Then a
//! new kind of task rolls out to the whole fleet.
//!
//! An agent that has to learn the new task from nothing starts with every
//! model looking the same, and pays for its exploration with failures. An
//! agent that can import a neighbour's tile starts with the neighbour's
//! evidence instead: [`Store::export`] and [`Store::import`] carry a tile's
//! record along with its content, and the importer's own gate decides what
//! to do with it. A bundle that fills a vacancy is adopted with its record.
//! A bundle that matches a tile the importer already has changes nothing,
//! because a copy is not evidence.
//!
//! The run is done twice, once with the agents exchanging tiles and once on
//! their own, and the acceptance rates for the new task are printed side by
//! side. With a two-model catalog the head start is small: an agent learns a
//! two-way choice from nothing in a few dozen requests. Exchange pays where
//! that is not true, when the catalog is large, failures are expensive, or a
//! neighbour has learned something that took many failures to find. Each store has a different [`Params::node_id`], so the lineages the
//! three agents derive for their own discoveries are distinct, and the
//! [`Convergence`] tracker can tell who found what.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{
    AgentId, Candidate, Convergence, FeedbackProcessor, Params, Rng, Servo, Store, Subject, TileId,
};
use {criterion as _, proptest as _, serde_json as _};

/// The models on the catalog.
const MODELS: [&str; 2] = ["frontier", "mid"];
/// The jobs, and how often each model passes the grader for each: the mid
/// model is the better translator, which only agent 0 has had reason to learn.
const JOBS: [(&str, [f64; 2]); 2] = [("summarize", [0.90, 0.80]), ("translate", [0.45, 0.90])];
const REQUESTS: usize = 1_200;
/// The request at which the second job reaches every agent.
const ROLLOUT_AT: usize = 600;
/// How often agents pass their strongest tiles to the next agent.
const EXCHANGE_EVERY: usize = 100;
/// Where a head start shows: the first requests after the rollout.
const EARLY_WINDOW: usize = 240;

struct Agent {
    store: Store<&'static str>,
    servo: Servo,
    rng: Rng,
    translate_passed: usize,
    translate_served: usize,
    /// The same, for the first requests after the rollout, which is where
    /// starting with a neighbour's evidence shows.
    early_passed: usize,
    early_served: usize,
}

impl Agent {
    fn new(node: u64, seed: u64) -> Self {
        let mut store = Store::new(Params {
            node_id: node,
            ..Params::default()
        })
        .expect("valid parameters");
        let root = store.root_scope();
        let router = store.agent("router");
        for (job, _) in JOBS {
            for model in MODELS {
                store
                    .admit(Candidate::new(job, root, router, model))
                    .expect("valid identifiers");
            }
        }
        Self {
            store,
            servo: Servo::new(FeedbackProcessor::default()),
            rng: Rng::seed(seed),
            translate_passed: 0,
            translate_served: 0,
            early_passed: 0,
            early_served: 0,
        }
    }

    fn root(&self) -> servo_mind::ScopeId {
        self.store.root_scope()
    }

    /// Serves one request for `job`, choosing through the store and recording
    /// what happened.
    fn serve(&mut self, job: &str, request: usize, world: &mut Rng) {
        let root = self.root();
        let router = self.store.agent("router");
        let rates = JOBS
            .iter()
            .find(|(name, _)| *name == job)
            .expect("a known job")
            .1;
        let mut tile = self
            .store
            .choose(job, root, &mut self.rng)
            .map(servo_mind::Tile::id);
        if tile.is_none() {
            for model in MODELS {
                self.store
                    .admit(Candidate::new(job, root, router, model))
                    .expect("valid identifiers");
            }
            tile = self
                .store
                .choose(job, root, &mut self.rng)
                .map(servo_mind::Tile::id);
        }
        let model = tile.map_or(1, |tile| {
            usize::from(*self.store.get(tile).expect("chosen").payload() == "mid")
        });
        let passed = world.next_f64() < rates[model];
        if let Some(tile) = tile {
            self.store.record_outcome(tile, passed).expect("active");
        }
        self.translate_served += usize::from(job == "translate");
        self.translate_passed += usize::from(job == "translate" && passed);
        let early = job == "translate" && request < ROLLOUT_AT + EARLY_WINDOW;
        self.early_served += usize::from(early);
        self.early_passed += usize::from(early && passed);
    }

    fn early_rate(&self) -> f64 {
        self.early_passed as f64 * 100.0 / self.early_served as f64
    }

    /// The strongest active tile for a job, if the agent has earned one.
    fn best(&self, job: &str) -> Option<TileId> {
        self.store.best(job, self.root()).map(servo_mind::Tile::id)
    }

    fn translate_rate(&self) -> f64 {
        self.translate_passed as f64 * 100.0 / self.translate_served as f64
    }
}

/// Runs the fleet with or without exchange.
fn run(exchange: bool) -> Vec<Agent> {
    let mut agents: Vec<Agent> = (0..3)
        .map(|node| {
            Agent::new(
                u64::try_from(node).expect("small"),
                40 + u64::try_from(node).expect("small"),
            )
        })
        .collect();
    let mut world = Rng::seed(3);
    for request in 0..REQUESTS {
        for (index, agent) in agents.iter_mut().enumerate() {
            // Agent 0 has always done both jobs. The others start the second
            // one at the rollout.
            let jobs: Vec<&str> = if index == 0 || request >= ROLLOUT_AT {
                JOBS.iter().map(|(job, _)| *job).collect()
            } else {
                vec![JOBS[0].0]
            };
            agent.serve(jobs[request % jobs.len()], request, &mut world);
            if request % 50 == 49 {
                agent
                    .servo
                    .cycle(&mut agent.store)
                    .expect("valid parameters");
            }
        }
        if exchange && request % EXCHANGE_EVERY == EXCHANGE_EVERY - 1 {
            // Every agent passes its strongest tile for each job to the next one.
            let bundles: Vec<Vec<_>> = agents
                .iter()
                .map(|agent| {
                    JOBS.iter()
                        .filter_map(|(job, _)| {
                            agent
                                .best(job)
                                .and_then(|tile| agent.store.export(tile).ok())
                        })
                        .collect()
                })
                .collect();
            let count = bundles.len();
            for (index, agent) in agents.iter_mut().enumerate() {
                for bundle in &bundles[(index + count - 1) % count] {
                    let _ = agent
                        .store
                        .import(bundle.clone())
                        .expect("a bundle this crate exported");
                }
            }
        }
    }
    agents
}

fn main() {
    let alone = run(false);
    let fleet = run(true);

    println!(
        "Three agents; two jobs; two models. The mid model is much better at translating, and only agent 0 knows it."
    );
    println!("The translate job reaches the other two at request {ROLLOUT_AT}.");
    println!();
    println!(
        "{:<8}{:>22}{:>18}{:>20}{:>18}",
        "Agent", "First 240, alone", "First 240, fleet", "Whole run, alone", "Whole run, fleet"
    );
    for index in 0..3 {
        println!(
            "{:<8}{:>21.0}%{:>17.0}%{:>19.0}%{:>17.0}%",
            index,
            alone[index].early_rate(),
            fleet[index].early_rate(),
            alone[index].translate_rate(),
            fleet[index].translate_rate()
        );
    }
    let total = |agents: &[Agent]| {
        let (passed, served) = agents.iter().fold((0, 0), |(passed, served), agent| {
            (
                passed + agent.translate_passed,
                served + agent.translate_served,
            )
        });
        passed as f64 * 100.0 / served as f64
    };
    println!(
        "{:<10}{:>23.0}%{:>21.0}%",
        "all",
        total(&alone),
        total(&fleet)
    );
    println!();
    for (label, agents) in [("on its own", &alone), ("in a fleet", &fleet)] {
        let best: Vec<&str> = agents
            .iter()
            .map(|agent| {
                agent.best("translate").map_or("nothing", |tile| {
                    agent.store.get(tile).expect("tile").payload()
                })
            })
            .collect();
        println!("Strongest translate tile at the end, {label}: {best:?}.");
    }
    let adopted: Vec<usize> = fleet
        .iter()
        .map(|agent| {
            agent
                .store
                .candidates("translate", agent.root())
                .into_iter()
                .filter(|tile| {
                    agent
                        .store
                        .agent_name(tile.origin())
                        .is_ok_and(|name| name.ends_with("@0"))
                })
                .count()
        })
        .collect();
    println!("Translate tiles each agent holds that came from agent 0: {adopted:?}.");
    println!("A two-model catalog is learned from nothing in a few dozen requests, so the head");
    println!("start is small here. Exchange matters when the catalog is large, when failures are");
    println!("expensive, or when what a neighbour learned took many failures to find.");
    println!();

    // What the fleet knows, counted by who found it rather than by how many hold it.
    let subject = Subject::of("translate");
    let mut convergence = Convergence::new(2, 0.5).expect("valid");
    for (index, agent) in fleet.iter().enumerate() {
        for tile in agent.store.candidates("translate", agent.root()) {
            convergence.observe(
                subject,
                AgentId::from_raw(u64::try_from(index).expect("small")),
                tile.lineage(),
                1,
            );
        }
    }
    let report = convergence.report(subject);
    println!(
        "Convergence on translate: {} tiles held across the fleet, {} independent lineages, converged: {}.",
        convergence.observations(subject),
        report.independent,
        report.converged
    );
}
