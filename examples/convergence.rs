//! Convergence versus counting copies.
//!
//! Run with `cargo run --example convergence`.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{AgentId, Convergence, Lineage, Subject};
use {criterion as _, proptest as _, serde_json as _};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let subject = Subject::of("the shelf is at 40 fathoms");
    let mut fleet = Convergence::new(3, 0.8)?;
    let photocopy = Lineage::new(1);

    println!("copies  independent  vote-share  converged?");
    for copies in [1_u64, 2, 5, 10, 50, 100] {
        fleet.observe(subject, AgentId::from_raw(copies), photocopy, 40);
        let report = fleet.report(subject);
        let (_, share) = fleet.vote(subject).ok_or("observations exist")?;
        println!(
            "{:>6}  {:>11}  {:>9.0}%  {}",
            copies,
            report.independent,
            share * 100.0,
            report.converged
        );
    }
    println!();

    // Two more agents arrive at the same claim on their own.
    fleet.observe(subject, AgentId::from_raw(1_000), Lineage::new(2), 40);
    fleet.observe(subject, AgentId::from_raw(1_001), Lineage::new(3), 40);
    let report = fleet.report(subject);
    println!(
        "after two independent discoveries: independent={}, agreement={:.2}, converged={}",
        report.independent, report.agreement, report.converged
    );

    // One of them changes its mind: three lineages, two opinions.
    fleet.observe(subject, AgentId::from_raw(1_001), Lineage::new(3), 41);
    let report = fleet.report(subject);
    println!(
        "after one of them dissents:    independent={}, agreement={:.2}, converged={}",
        report.independent, report.agreement, report.converged
    );
    Ok(())
}
