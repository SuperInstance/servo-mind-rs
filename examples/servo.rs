//! The servo adapting a store's parameters across epochs.
//!
//! Run with `cargo run --example servo`.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{Candidate, FeedbackProcessor, Servo, Store};
use {criterion as _, proptest as _, serde_json as _};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut store = Store::new(servo_mind::Params::default())?;
    let root = store.root_scope();
    let worker = store.agent("worker");
    let tile = store
        .admit(Candidate::new("greet", root, worker, "hello").pin())?
        .id()
        .ok_or("admitted")?;

    let mut servo = Servo::new(FeedbackProcessor::default());
    println!("epoch  win-rate  trend   retention  explore  adjustments");
    for (epoch, success_rate) in [
        0.9_f64, 0.9, 0.9, 0.2, 0.2, 0.2, 0.2, 0.2, 0.2, 0.2, 0.2, 0.9, 0.9, 0.9, 0.9, 0.9,
    ]
    .into_iter()
    .enumerate()
    {
        // The world is hostile in the middle and friendly at the start and end.
        let successes = (20.0 * success_rate) as u64;
        for index in 0..20 {
            store.record_outcome(tile, (index as u64) < successes)?;
        }
        let report = servo.cycle(&mut store)?;
        let trend = report
            .snapshot
            .trend
            .map_or_else(|| "   -".to_owned(), |value| format!("{value:+.2}"));
        let adjustments: Vec<String> = report
            .adjustments
            .iter()
            .map(|adjustment| {
                format!(
                    "{:?}→{:.3} ({:?})",
                    adjustment.param, adjustment.to, adjustment.reason
                )
            })
            .collect();
        println!(
            "{:>5}  {:>8.2}  {:>6}  {:>9.3}  {:>6.2}  {}",
            epoch + 1,
            report.snapshot.win_rate,
            trend,
            store.params().retention,
            store.params().explore_rate,
            adjustments.join(", ")
        );
    }
    Ok(())
}
