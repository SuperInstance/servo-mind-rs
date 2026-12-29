//! Audit claim: *the optimal explorer-to-follower ratio in the fleet is about
//! 5:95.*
//!
//! The fleet's audit (claim "explorer:follower ratio") proposes running the
//! fleet at several explorer shares and measuring throughput, and would be
//! falsified if another share does as well or better. This simulation runs
//! that experiment on the toy world with exploration rates from 0% to 50%,
//! in a world that stays still and in one that inverts halfway through.
//!
//! Exploration rate is the probability that the policy tries a random arm
//! instead of the strongest one. Outcomes are always recorded and the store is
//! swept every 50 uses.
//!
//! Run with `cargo run --example sim_explorer_ratio`.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use {criterion as _, proptest as _, serde_json as _};
mod common;

use common::{World, pct, simulate};
use servo_mind::Params;

fn main() {
    let start = [0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9];
    let after = [0.9, 0.8, 0.7, 0.6, 0.5, 0.4, 0.3, 0.2];
    let uses = 3_000;
    let params = Params {
        seed_phase: 8,
        ..Params::default()
    };
    let rates = [0.0, 0.01, 0.05, 0.10, 0.20, 0.50];

    println!("world: 8 arms, rates 20%..90%; outcomes recorded; sweep every 50 uses\n");
    println!(
        "{:<16}  {:>22}  {:>26}",
        "policy", "still world", "world inverted at use 1500"
    );
    println!(
        "{:<16}  {:>10}  {:>11}  {:>10}  {:>14}",
        "explore rate", "overall", "best-possible", "overall", "after drift"
    );

    let best_possible = 0.9;
    for rate in rates {
        let still = simulate(
            World::new(&start, 7),
            params.clone(),
            rate,
            uses,
            None,
            0.35,
            true,
            |store| {
                store.sweep();
            },
        );
        let moving = simulate(
            World::new(&start, 7).with_drift(1_500, &after),
            params.clone(),
            rate,
            uses,
            Some(1_500),
            0.35,
            true,
            |store| {
                store.sweep();
            },
        );
        println!(
            "{:>7.0} ({:>4})  {:>10}  {:>11}  {:>10}  {:>14}",
            rate * 100.0,
            format!("{:?}", ratio(rate)),
            pct(still.overall),
            pct(best_possible),
            pct(moving.overall),
            pct(moving.after_drift)
        );
    }
    println!("\n\"best-possible\" is the top arm's rate; the gap to it is what exploration costs.");
}

/// The explorer-to-follower ratio as text, for the 5:95 comparison.
fn ratio(rate: f64) -> String {
    format!(
        "{}:{}",
        (rate * 100.0).round() as u64,
        ((1.0 - rate) * 100.0).round() as u64
    )
}
