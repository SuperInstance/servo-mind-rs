//! Audit claim: *measuring the gap between intent and outcome is the system's
//! self-knowledge.*
//!
//! The fleet's audit (claim "the gap is self-knowledge") proposes comparing
//! rooms that measure outcomes with rooms that do not, on two measures: how
//! fast they converge on a new problem, and how fast they correct when an old
//! truth becomes false. This simulation is that comparison.
//!
//! Four policies, on a world of six arms whose rates invert at use 1200:
//!
//! * **blind**: never records an outcome. The store is a static registry.
//! * **outcomes only**: records outcomes, never sweeps.
//! * **outcomes + sweep**: records outcomes and sweeps stale or discredited
//!   tiles every 50 uses. Swept arms can be rediscovered later, with a fresh
//!   record.
//! * **outcomes + sweep + servo**: as above, with the servo adapting
//!   retention every 50 uses.
//!
//! All policies choose the strongest active tile with 10% random exploration;
//! for the blind policy that is simply the first tile.
//!
//! Run with `cargo run --example sim_feedback`.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use {criterion as _, proptest as _, serde_json as _};
mod common;

use common::{Outcome, World, pct, simulate};
use servo_mind::{Params, Servo};

fn main() {
    let start = [0.9, 0.7, 0.5, 0.3, 0.1, 0.05];
    let after = [0.05, 0.1, 0.3, 0.5, 0.7, 0.9];
    let uses = 2_400;
    let drift = Some(1_200);
    let params = Params {
        seed_phase: 6,
        ..Params::default()
    };

    println!("world: 6 arms, rates 5%..90%, inverted at use 1200; 10% random exploration\n");
    println!(
        "{:<26} {:>8}  {:>12}  {:>22}  {:>7}",
        "policy", "overall", "before drift", "recovery (400 uses)", "stale"
    );

    let world = || World::new(&start, 11).with_drift(1_200, &after);

    // Blind: arms are still chosen and used, but the store is never told.
    let blind = simulate(
        world(),
        params.clone(),
        0.1,
        uses,
        drift,
        0.35,
        false,
        |_| {},
    );

    let outcomes_only = simulate(
        world(),
        params.clone(),
        0.1,
        uses,
        drift,
        0.35,
        true,
        |_| {},
    );
    let swept = simulate(
        world(),
        params.clone(),
        0.1,
        uses,
        drift,
        0.35,
        true,
        |store| {
            store.sweep();
        },
    );
    let mut servo = Servo::default();
    let adapted = simulate(
        world(),
        params.clone(),
        0.1,
        uses,
        drift,
        0.35,
        true,
        |store| {
            servo.cycle(store).expect("valid adjustments");
        },
    );

    let rows: [(&str, Outcome); 4] = [
        ("blind", blind),
        ("outcomes only", outcomes_only),
        ("outcomes + sweep", swept),
        ("outcomes + sweep + servo", adapted),
    ];
    for (name, outcome) in rows {
        println!(
            "{:<26} {:>8}  {:>12}  {:>22}  {:>7}",
            name,
            pct(outcome.overall),
            pct(outcome.before_drift),
            pct(outcome.after_drift),
            outcome.stale
        );
    }
    println!("\n\"stale\" counts active tiles for arms whose true rate is now below 35%.");
}
