//! A coding agent's recipe store: what procedure to follow for each kind of
//! task, learned from whether the procedure's changes passed the tests.
//!
//! Run it with `cargo run --release --example recipes`.
//!
//! Every recipe in the catalog is pinned: a curated recipe is never forgotten,
//! however long it goes unused. It only falls in rank.
//!
//! A **recipe** is a short procedure an agent follows to do a task: "add an
//! endpoint by writing the handler, then the test, then the route". The store
//! keeps one recipe tile per procedure, in a room per codebase, under a job
//! per kind of task. After the agent follows a recipe it records whether the
//! change passed the test suite, and the store learns which recipe to reach
//! for in which codebase.
//!
//! This example shows the parts a single-agent deployment uses that the
//! router does not: rooms addressed by name, pinned recipes that must survive
//! quiet periods, and answering the store's blind spots.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{
    Candidate, FeedbackProcessor, Params, ProbeTarget, Rng, ScopeId, Servo, Store, Tile,
};
use {criterion as _, proptest as _, serde_json as _};

/// A procedure, in plain words, with the chance it passes the tests in each
/// codebase. This is the hidden world; the store only ever sees pass or fail.
#[derive(Clone, Copy)]
struct Recipe {
    text: &'static str,
    /// Pass rates for the `api` and the `cli` codebase.
    rate: [f64; 2],
}

const CATALOG: [[Recipe; 2]; 3] = [
    [
        Recipe {
            text: "write the handler, then the test, then the route",
            rate: [0.92, 0.45],
        },
        Recipe {
            text: "write a failing test, make it pass, then wire the route",
            rate: [0.70, 0.85],
        },
    ],
    [
        Recipe {
            text: "rerun the test three times, then read the failure",
            rate: [0.55, 0.60],
        },
        Recipe {
            text: "run the test alone, then bisect the shared fixtures",
            rate: [0.90, 0.88],
        },
    ],
    [
        Recipe {
            text: "write the up and down migrations, then run both",
            rate: [0.85, 0.40],
        },
        Recipe {
            text: "copy the schema test, add the column, then write the migration",
            rate: [0.65, 0.80],
        },
    ],
];

const JOBS: [&str; 3] = ["add-endpoint", "fix-flaky-test", "write-migration"];
const CODEBASES: [&str; 2] = ["acme-api", "acme-cli"];
const TASKS: usize = 2_400;

fn main() {
    let mut store =
        Store::<&'static str>::new(Params::default()).expect("default parameters are valid");
    let agent = store.agent("coder");
    let rooms: Vec<ScopeId> = CODEBASES
        .iter()
        .map(|codebase| {
            store
                .scope_from_names(&["codebases", codebase])
                .expect("valid names")
        })
        .collect();
    let mut servo = Servo::new(FeedbackProcessor::default());
    let mut world = Rng::seed(21);
    let mut rng = Rng::seed(5);
    let mut passed = 0;

    for task in 0..TASKS {
        let (job, codebase) = (JOBS[task % 3], (task / 3) % 2);
        let room = rooms[codebase];
        // Choose through the store, seeding the catalog the first time.
        let chosen = store
            .choose(job, room, &mut rng)
            .map(|tile| *tile.payload());
        let recipe = if let Some(recipe) = chosen {
            recipe
        } else {
            let seeded = seed(&mut store, job, room, agent).expect("a seeded recipe");
            *store.get(seeded).expect("tile").payload()
        };
        // Follow the recipe; the test suite decides.
        let rate = CATALOG[JOBS.iter().position(|j| *j == job).expect("known")]
            .iter()
            .find(|r| r.text == recipe)
            .expect("from the catalog")
            .rate[codebase];
        let ok = world.next_f64() < rate;
        let tile = store
            .candidates(job, room)
            .into_iter()
            .find(|tile| *tile.payload() == recipe)
            .expect("chosen")
            .id();
        store.record_outcome(tile, ok).expect("active");
        passed += usize::from(ok);

        if task % 30 == 29 {
            servo.cycle(&mut store).expect("valid parameters");
            answer_uncontested_jobs(&mut store, agent);
        }
    }

    println!(
        "Recipe store after {TASKS} tasks across {} codebases: {passed} passed ({}%).",
        CODEBASES.len(),
        passed * 100 / TASKS
    );
    println!();
    report(&store, &rooms);
    retire_one(&mut store, rooms[1]);
}

/// Prints what the store learned, per codebase.
fn report(store: &Store<&'static str>, rooms: &[ScopeId]) {
    println!("Recipes by codebase (job -> recipe, evaporated record):");
    for (index, codebase) in CODEBASES.iter().enumerate() {
        println!("  {codebase}:");
        for job in JOBS {
            let tile: &Tile<&'static str> =
                store.best(job, rooms[index]).expect("a recipe survived");
            println!(
                "    {:<16} -> {:<60} {:.0}% over {:.0} recent outcomes",
                job,
                tile.payload(),
                tile.strength(store.params().retention, store.now()) * 100.0,
                tile.evidence(store.params().retention, store.now()).total()
            );
        }
    }
}

/// A job with one recipe has nothing to fall back on: offer the other one.
fn answer_uncontested_jobs(store: &mut Store<&'static str>, agent: servo_mind::AgentId) {
    let uncontested: Vec<(String, ScopeId)> = store
        .blind_spots()
        .into_iter()
        .filter_map(|spot| match spot.target {
            ProbeTarget::Uncontested { job, scope } => Some((job, scope)),
            _ => None,
        })
        .collect();
    for (job, room) in uncontested {
        seed(store, &job, room, agent);
    }
}

/// Nothing in a curated catalog is ever forgotten, so a quiet month costs the
/// store nothing. Unpin one recipe and the sweep takes it like any other
/// unused tile.
fn retire_one(store: &mut Store<&'static str>, room: ScopeId) {
    let retiring = store.best("write-migration", room).expect("recipe").id();
    store.pin(retiring, false).expect("active");
    // The servo has raised retention while the store was healthy, so it takes
    // a long quiet period before anything fades.
    store.advance(20_000);
    let swept = store.sweep();
    println!();
    println!(
        "After a quiet period of 20,000 ticks the sweep forgot {} recipe: the one that was unpinned. The other {} pinned recipes are unaffected.",
        swept.len(),
        store.active_count()
            - usize::from(store.get(retiring).is_some_and(servo_mind::Tile::is_active))
    );
    println!(
        "The store now has {} blind spots, {} of them rooms with nothing in them.",
        store.blind_spots().len(),
        store
            .blind_spots()
            .iter()
            .filter(|spot| matches!(spot.target, ProbeTarget::Coverage(_)))
            .count()
    );
    println!(
        "The servo left the store at retention {:.3} and exploration {:.1}%.",
        store.params().retention,
        store.params().explore_rate * 100.0
    );
}

/// Registers every recipe in the catalog for `job` in `room`. A recipe the
/// sweep removed comes back as a rediscovery with a clean record.
fn seed(
    store: &mut Store<&'static str>,
    job: &str,
    room: ScopeId,
    agent: servo_mind::AgentId,
) -> Option<servo_mind::TileId> {
    let catalog = CATALOG[JOBS.iter().position(|j| *j == job)?];
    for recipe in catalog {
        // Catalog recipes are pinned. A curated recipe is never forgotten,
        // however long it goes unused; it only falls in rank. Without the
        // pin, a recipe the sweep removed would come back as an untried tile
        // and be swept again before exploration had a chance to try it.
        store
            .admit(Candidate::new(job, room, agent, recipe.text).pin())
            .expect("valid identifiers");
    }
    store.best(job, room).map(Tile::id)
}
