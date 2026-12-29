//! Convergence across a fleet versus counting copies.

#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{AgentId, Convergence, Error, Lineage, Subject};
use {criterion as _, proptest as _, serde_json as _};

#[test]
fn copies_are_not_independent() {
    let subject = Subject::of("shelf-depth");
    let mut fleet = Convergence::new(3, 0.9).expect("valid");
    let lineage = Lineage::new(1);
    for agent in 0..1_000_u64 {
        fleet.observe(subject, AgentId::from_raw(agent), lineage, 40);
    }
    let report = fleet.report(subject);
    assert_eq!(report.independent, 1);
    assert!(!report.converged);
    let (claim, share) = fleet.vote(subject).expect("observations exist");
    assert_eq!(claim, 40);
    assert!(
        (share - 1.0).abs() < 1e-12,
        "a vote is unanimous after one photocopy"
    );
}

#[test]
fn independent_agreement_converges() {
    let subject = Subject::of("shelf-depth");
    let mut fleet = Convergence::new(3, 0.9).expect("valid");
    for agent in 0..3_u64 {
        fleet.observe(
            subject,
            AgentId::from_raw(agent),
            Lineage::new(agent + 10),
            40,
        );
    }
    let report = fleet.report(subject);
    assert!(report.converged);
    assert_eq!(report.independent, 3);
    assert_eq!(report.leading_claim, Some(40));
    assert!((report.agreement - 1.0).abs() < 1e-12);
}

#[test]
fn disagreement_below_the_threshold_does_not_converge() {
    let subject = Subject::of("x");
    let mut fleet = Convergence::new(3, 0.75).expect("valid");
    for agent in 0..4_u64 {
        let claim = if agent == 3 { 41 } else { 40 };
        fleet.observe(
            subject,
            AgentId::from_raw(agent),
            Lineage::new(agent + 10),
            claim,
        );
    }
    let report = fleet.report(subject);
    assert_eq!(report.independent, 4);
    assert_eq!(report.leading_claim, Some(40));
    assert!((report.agreement - 0.75).abs() < 1e-12);
    assert!(report.converged, "exactly at the threshold counts");

    fleet.observe(subject, AgentId::from_raw(4), Lineage::new(20), 41);
    assert!(!fleet.report(subject).converged, "2 of 5 is below 0.75");
}

#[test]
fn subjects_are_independent() {
    let mut fleet = Convergence::new(1, 1.0).expect("valid");
    let a = Subject::of("a");
    let b = Subject::of("b");
    fleet.observe(a, AgentId::from_raw(0), Lineage::new(1), 1);
    assert!(fleet.report(a).converged);
    assert!(!fleet.report(b).converged);
    assert_eq!(fleet.observations(a), 1);
    assert_eq!(fleet.observations(b), 0);
}

#[test]
fn lineages_are_distinct_per_seed_and_subjects_are_stable() {
    assert_ne!(Lineage::new(1), Lineage::new(2));
    assert_eq!(Subject::of("a"), Subject::of("a"));
    assert_ne!(Subject::of("a"), Subject::of("b"));
}

#[test]
fn invalid_thresholds_are_rejected() {
    assert_eq!(
        Convergence::new(0, 0.9),
        Err(Error::InvalidParams {
            param: "min_independent",
            value: 0.0
        })
    );
    assert_eq!(
        Convergence::new(2, 0.0),
        Err(Error::InvalidParams {
            param: "min_agreement",
            value: 0.0
        })
    );
    assert!(Convergence::new(2, 1.5).is_err());
    assert!(Convergence::new(2, f64::NAN).is_err());
}
