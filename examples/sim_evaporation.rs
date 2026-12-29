//! Audit claim: *evaporation at about 1% per tick is the right default.*
//!
//! The fleet's own audit (dog-food-audit, claim "pheromone evaporation
//! necessity") proposes testing evaporation rates from 0 to 0.5 against each
//! other, and asks whether the rate should be dynamic instead of fixed. This
//! simulation runs exactly that comparison on a toy world.
//!
//! Policies compared, all recording every outcome and sweeping every 50 uses:
//!
//! * fixed retention from `1.0` (never forget) down to `0.90` (forget 10% per
//!   tick), and
//! * the [`Servo`], which starts at the default `0.99` and moves retention
//!   between epochs based on the recent win rate.
//!
//! The world has eight arms with success rates from 20% to 90%, and at use
//! 1500 it inverts them, so whatever a policy had learned becomes wrong.
//!
//! Run with `cargo run --example sim_evaporation`.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use {criterion as _, proptest as _, serde_json as _};
mod common;

use common::{Outcome, World, pct, simulate};
use servo_mind::{Params, Servo};

fn main() {
    let start = [0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9];
    let after = [0.9, 0.8, 0.7, 0.6, 0.5, 0.4, 0.3, 0.2];
    let uses = 3_000;
    let drift = Some(1_500);

    println!(
        "world: 8 arms, rates 20%..90%, inverted at use 1500; 10% random exploration; sweep every 50 uses\n"
    );
    println!(
        "{:<22} {:>8}  {:>12}  {:>14}  {:>7}  {:>6}",
        "policy", "overall", "before drift", "recovery", "active", "stale"
    );

    let mut rows: Vec<(&'static str, Outcome)> = Vec::new();
    for retention in [1.0, 0.999, 0.995, 0.99, 0.97, 0.95, 0.90] {
        let params = Params {
            retention,
            seed_phase: 8,
            ..Params::default()
        };
        let world = World::new(&start, 7).with_drift(1_500, &after);
        let name: &'static str = match retention {
            1.0 => "fixed retention 1.000",
            0.999 => "fixed retention 0.999",
            0.995 => "fixed retention 0.995",
            0.99 => "fixed retention 0.990",
            0.97 => "fixed retention 0.970",
            0.95 => "fixed retention 0.950",
            _ => "fixed retention 0.900",
        };
        let outcome = simulate(world, params, 0.1, uses, drift, 0.35, true, |store| {
            store.sweep();
        });
        rows.push((name, outcome));
    }

    let params = Params {
        retention: 0.99,
        seed_phase: 8,
        ..Params::default()
    };
    let world = World::new(&start, 7).with_drift(1_500, &after);
    let mut servo = Servo::default();
    let outcome = simulate(world, params, 0.1, uses, drift, 0.35, true, |store| {
        servo.cycle(store).expect("valid adjustments");
    });
    rows.push(("servo (adaptive)", outcome));

    for (name, outcome) in &rows {
        println!(
            "{:<22} {:>8}  {:>12}  {:>14}  {:>7}  {:>6}",
            name,
            pct(outcome.overall),
            pct(outcome.before_drift),
            pct(outcome.after_drift),
            outcome.active,
            outcome.stale
        );
    }
    println!(
        "\n\"recovery\" is the success rate over the 400 uses after the inversion; \"stale\" counts active\ntiles for arms whose true rate is now below 35%."
    );
    println!(
        "Servo retention at the end: {:.3}",
        rows.last()
            .map_or(0.0, |(_, outcome)| outcome.final_retention)
    );
}
