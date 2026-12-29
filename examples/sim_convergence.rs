//! Audit claim: *if the same path works in several rooms, it is real
//! structure*, and its falsification test: *does cross-room replicability
//! inflate confidence in false signals?*
//!
//! The fleet's audit (claim "cross-room invariant signal") proposes planting a
//! known-false claim across many rooms and measuring whether replicability
//! inflates confidence in it. This simulation does that with a majority vote
//! on one side and [`Convergence`] on the other.
//!
//! A false claim (`7`) is held by however many agents, all copying one
//! another. A true claim (`40`) is found independently by `k` agents. The
//! table shows what each method concludes as the number of copies grows.
//!
//! Run with `cargo run --example sim_convergence`.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{AgentId, Convergence, Lineage, Subject};
use {criterion as _, proptest as _, serde_json as _};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let subject = Subject::of("shelf-depth");
    println!(
        "false claim 7 is copied N times from one source; true claim 40 is found independently k times\n"
    );
    println!(
        "{:>8}  {:>3}  {:>14}  {:>12}  {:>13}  {:<14}",
        "copies N", "k", "vote picks", "vote share", "converged on", "verdict"
    );

    for independent in [0_usize, 1, 2, 3] {
        for copies in [1_u64, 10, 100, 1_000] {
            let mut fleet = Convergence::new(3, 0.6)?;
            let copied = Lineage::new(1);
            for agent in 0..copies {
                fleet.observe(subject, AgentId::from_raw(agent), copied, 7);
            }
            for agent in 0..independent {
                fleet.observe(
                    subject,
                    AgentId::from_raw(100_000 + agent as u64),
                    Lineage::new(10 + agent as u64),
                    40,
                );
            }
            let report = fleet.report(subject);
            let (vote_claim, vote_share) = fleet.vote(subject).ok_or("observations exist")?;
            let converged_on = if report.converged {
                format!("{}", report.leading_claim.unwrap_or(0))
            } else {
                "-".to_owned()
            };
            let verdict = if report.converged && report.leading_claim == Some(40) {
                "correct"
            } else if report.converged {
                "WRONG"
            } else {
                "not converged"
            };
            println!(
                "{:>8}  {:>3}  {:>14}  {:>11.1}%  {:>13}  {:<14}",
                copies,
                independent,
                vote_claim,
                vote_share * 100.0,
                converged_on,
                verdict
            );
        }
        println!();
    }
    println!(
        "A vote is won by whoever holds the most copies. Convergence needs three lineages that"
    );
    println!("agree, and a lineage that only copies another does not count as independent.");
    Ok(())
}
