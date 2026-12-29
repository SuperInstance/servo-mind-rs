//! The sweep: staleness, discrediting, protection, and what is left alone.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{Candidate, Cause, Params, Status, Store};
use {criterion as _, proptest as _, serde_json as _};

fn fresh_store() -> Store<&'static str> {
    Store::new(Params {
        seed_phase: 0,
        ..Params::default()
    })
    .expect("default parameters are valid")
}

/// Lets idle time pass.
fn idle(store: &mut Store<&'static str>, ticks: u64) {
    store.advance(ticks);
}

#[test]
fn a_failing_tile_is_discredited_only_with_enough_evidence() {
    let mut store = fresh_store();
    let root = store.root_scope();
    let a = store.agent("a");
    let dud = store
        .admit(Candidate::new("job", root, a, "dud"))
        .expect("valid ids")
        .id()
        .expect("admitted");

    for _ in 0..5 {
        store.record_outcome(dud, false).expect("active");
    }
    assert!(
        store.sweep().is_empty(),
        "five failures still leave the upper bound above the threshold"
    );

    store.record_outcome(dud, false).expect("active");
    let report = store.sweep();
    assert_eq!(report.discredited(), &[dud]);
    assert_eq!(report.stale(), [] as [servo_mind::TileId; 0]);
    assert_eq!(
        store.get(dud).unwrap().status(),
        Status::Dead {
            cause: Cause::Discredited
        }
    );
    assert_eq!(store.active_count(), 0);
    assert_eq!(store.len(), 1, "the tombstone is retained");
}

#[test]
fn one_failure_never_discredits() {
    let mut store = fresh_store();
    let root = store.root_scope();
    let a = store.agent("a");
    let tile = store
        .admit(Candidate::new("job", root, a, "x"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    store.record_outcome(tile, false).expect("active");
    assert!(store.sweep().is_empty());
}

#[test]
fn an_untried_tile_gets_a_trial_period_then_goes_stale() {
    let mut store = fresh_store();
    let root = store.root_scope();
    let a = store.agent("a");
    let tile = store
        .admit(Candidate::new("job", root, a, "x"))
        .expect("valid ids")
        .id()
        .expect("admitted");

    // Novelty is one unit; at retention 0.99 it halves in about 69 ticks.
    idle(&mut store, 60);
    assert!(store.sweep().is_empty(), "still inside the trial period");
    idle(&mut store, 10);
    let report = store.sweep();
    assert_eq!(report.stale(), &[tile]);
    assert_eq!(
        store.get(tile).unwrap().status(),
        Status::Dead {
            cause: Cause::Stale
        }
    );
}

#[test]
fn evidence_evaporates_and_refreshing_it_resets_the_clock() {
    let mut store = fresh_store();
    let root = store.root_scope();
    let a = store.agent("a");
    let tile = store
        .admit(Candidate::new("job", root, a, "x"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    for _ in 0..10 {
        store.record_outcome(tile, true).expect("active");
    }
    // Ten wins fade below half a unit after about 300 ticks at 1% per tick.
    idle(&mut store, 250);
    assert!(store.sweep().is_empty());
    idle(&mut store, 60);
    assert_eq!(store.sweep().stale(), &[tile]);

    // A tile that keeps being used never goes stale.
    let mut store = fresh_store();
    let root = store.root_scope();
    let a = store.agent("a");
    let tile = store
        .admit(Candidate::new("job", root, a, "x"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    for _ in 0..2_000 {
        store.record_outcome(tile, true).expect("active");
        idle(&mut store, 5);
    }
    assert!(store.sweep().is_empty());
    assert_eq!(store.get(tile).unwrap().wins(), 2_000);
}

#[test]
fn pinned_tiles_survive_both_rules() {
    let mut store = fresh_store();
    let root = store.root_scope();
    let a = store.agent("a");
    let dud = store
        .admit(Candidate::new("job", root, a, "dud").pin())
        .expect("valid ids")
        .id()
        .expect("admitted");
    for _ in 0..20 {
        store.record_outcome(dud, false).expect("active");
    }
    idle(&mut store, 1_000);
    assert!(store.sweep().is_empty());

    // Unpinning exposes it again.
    store.pin(dud, false).expect("active");
    let report = store.sweep();
    assert_eq!(report.len(), 1);
    assert_ne!(store.get(dud).unwrap().status(), Status::Active);
}

#[test]
fn superseded_and_retracted_tiles_are_not_swept() {
    let mut store = fresh_store();
    let root = store.root_scope();
    let a = store.agent("a");
    let one = store
        .admit(Candidate::new("job", root, a, "one"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let two = store
        .admit(Candidate::new("job", root, a, "two").falsifies([one]))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let three = store
        .admit(Candidate::new("other", root, a, "three"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    store.retract(three).expect("active");
    for _ in 0..10 {
        store
            .record_outcome(one, false)
            .expect("superseded tiles accept outcomes");
    }

    idle(&mut store, 1_000);
    let report = store.sweep();
    assert_eq!(report.stale(), &[two], "only the active tile can go stale");
    assert_eq!(
        store.get(one).unwrap().status(),
        Status::Superseded { by: two }
    );
    assert_eq!(store.get(three).unwrap().status(), Status::Retracted);
}

#[test]
fn retention_one_never_forgets() {
    let mut store = Store::new(Params {
        seed_phase: 0,
        retention: 1.0,
        ..Params::default()
    })
    .expect("valid");
    let root = store.root_scope();
    let a = store.agent("a");
    let tile = store
        .admit(Candidate::new("job", root, a, "x"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    store.record_outcome(tile, true).expect("active");
    idle(&mut store, 100_000);
    assert!(store.sweep().is_empty());
}

#[test]
fn outcomes_on_a_dead_tile_are_an_error() {
    let mut store = fresh_store();
    let root = store.root_scope();
    let a = store.agent("a");
    let dud = store
        .admit(Candidate::new("job", root, a, "dud"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    for _ in 0..6 {
        store.record_outcome(dud, false).expect("active");
    }
    store.sweep();
    assert_eq!(
        store.record_outcome(dud, true),
        Err(servo_mind::Error::NotActive { id: dud })
    );
}
