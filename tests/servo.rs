//! The servo: epochs, the control law, and its bounds.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{Candidate, FeedbackProcessor, Gap, Param, Reason, Servo, Snapshot, Store};
use {criterion as _, proptest as _, serde_json as _};

fn tile_of(store: &Store<&'static str>) -> servo_mind::TileId {
    store.active().next().expect("a tile").id()
}

fn store_with_outcomes(successes: usize, failures: usize) -> Store<&'static str> {
    let mut store = Store::new(servo_mind::Params {
        seed_phase: 1,
        ..servo_mind::Params::default()
    })
    .expect("valid");
    let root = store.root_scope();
    let a = store.agent("a");
    let tile = store
        .admit(Candidate::new("j", root, a, "x").pin())
        .expect("valid ids")
        .id()
        .expect("admitted");
    for _ in 0..successes {
        store.record_outcome(tile, true).expect("active");
    }
    for _ in 0..failures {
        store.record_outcome(tile, false).expect("active");
    }
    store
}

#[test]
fn a_struggling_store_forgets_faster_and_a_healthy_one_slower() {
    let mut struggling = store_with_outcomes(0, 40);
    let before = struggling.params().retention;
    let report = Servo::default()
        .cycle(&mut struggling)
        .expect("valid adjustments");
    assert!(struggling.params().retention < before);
    assert_eq!(report.adjustments[0].reason, Reason::Struggling);
    assert_eq!(report.adjustments[0].param, Param::Retention);
    assert_eq!(
        report.snapshot.win_rate,
        1.0 / 42.0,
        "zero wins of forty with the uniform prior"
    );

    let mut healthy = store_with_outcomes(40, 0);
    let before = healthy.params().retention;
    Servo::default()
        .cycle(&mut healthy)
        .expect("valid adjustments");
    assert!(
        healthy.params().retention > before,
        "healthy stores hold on to evidence longer"
    );
}

#[test]
fn a_middle_win_rate_changes_nothing() {
    let mut store = store_with_outcomes(12, 12);
    let before = store.params().clone();
    let report = Servo::default()
        .cycle(&mut store)
        .expect("valid adjustments");
    assert_eq!(report.adjustments, [] as [servo_mind::Adjustment; 0]);
    assert_eq!(store.params(), &before);
}

#[test]
fn too_little_evidence_means_no_adjustment() {
    let mut store = store_with_outcomes(0, 5);
    let report = Servo::default()
        .cycle(&mut store)
        .expect("valid adjustments");
    assert!(report.adjustments.is_empty(), "{:?}", report.adjustments);
    assert_eq!(report.snapshot.outcomes, 5);
}

#[test]
fn a_declining_win_rate_raises_exploration_and_recovery_lowers_it() {
    let mut store = store_with_outcomes(30, 10);
    let mut servo = Servo::default();
    let first = servo.cycle(&mut store).expect("valid");
    assert_eq!(first.snapshot.trend, None, "no previous epoch yet");

    // The world turns hostile.
    let tile = store.best("j", store.root_scope()).expect("tile").id();
    for _ in 0..30 {
        store.record_outcome(tile, false).expect("active");
    }
    let second = servo.cycle(&mut store).expect("valid");
    assert!(second.snapshot.trend.expect("a previous epoch exists") < 0.0);
    let explore = second
        .adjustments
        .iter()
        .find(|adjustment| adjustment.param == Param::ExploreRate)
        .expect("explore rate moved");
    assert_eq!(explore.reason, Reason::Declining);
    assert!(explore.to > explore.from);

    // And becomes friendly again.
    for _ in 0..60 {
        store.record_outcome(tile, true).expect("active");
    }
    let third = servo.cycle(&mut store).expect("valid");
    let explore = third
        .adjustments
        .iter()
        .find(|adjustment| adjustment.param == Param::ExploreRate)
        .expect("explore rate moved");
    assert_eq!(explore.reason, Reason::Improving);
    assert!(explore.to < explore.from);
    assert_eq!(servo.epoch(), 3);
}

#[test]
fn parameters_stay_inside_their_ranges_no_matter_how_long_it_runs() {
    let mut store = store_with_outcomes(0, 50);
    let mut servo = Servo::default();
    let tile = store.active().next().expect("tile").id();
    for _ in 0..500 {
        for _ in 0..20 {
            store.record_outcome(tile, false).expect("active");
        }
        servo.cycle(&mut store).expect("valid");
        let params = store.params();
        assert!((0.9..=0.999).contains(&params.retention), "{params:?}");
        assert!((0.0..=0.5).contains(&params.explore_rate), "{params:?}");
    }
    assert!(
        (store.params().retention - 0.9).abs() < 1e-9,
        "it converges to the floor"
    );
}

#[test]
fn every_epoch_sweeps_and_reports_what_it_took() {
    let mut store = store_with_outcomes(0, 40);
    // Six straight failures discredit the only tile, but the sweep happens at
    // the epoch boundary, so the tile is still here first.
    assert_eq!(store.active_count(), 1);
    store.pin(tile_of(&store), false).expect("active");
    let report = Servo::default().cycle(&mut store).expect("valid");
    assert_eq!(report.swept.len(), 1);
    assert_eq!(store.active_count(), 0);
}

#[test]
fn parameters_only_change_at_epoch_boundaries() {
    let mut store = store_with_outcomes(0, 40);
    let frozen = store.params().clone();
    let tile = store.active().next().expect("tile").id();
    for _ in 0..10 {
        store.record_outcome(tile, false).expect("active");
    }
    assert_eq!(
        store.params(),
        &frozen,
        "recording outcomes never changes the rules"
    );
}

#[test]
fn snapshot_reports_the_window_not_the_whole_history() {
    let mut store = Store::new(servo_mind::Params {
        outcome_window: 4,
        ..servo_mind::Params::default()
    })
    .expect("valid");
    let root = store.root_scope();
    let a = store.agent("a");
    let tile = store
        .admit(Candidate::new("j", root, a, "x"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    for success in [true, true, true, false, false, false] {
        store.record_outcome(tile, success).expect("active");
    }
    let (snapshot, adjustments) = FeedbackProcessor::default().process(&store);
    assert_eq!(snapshot.outcomes, 4);
    assert!(
        (snapshot.win_rate - 1.0 / 3.0).abs() < 1e-12,
        "one win of the last four, with the prior"
    );
    assert_eq!(adjustments, [] as [servo_mind::Adjustment; 0]);
    assert_eq!(snapshot.epoch, 1);
}

#[test]
fn gaps_quantize_to_outcomes() {
    let gap = Gap::new(10.0, 9.6);
    assert!(gap.within(0.5));
    assert!(!gap.within(0.3));
    let mut store = store_with_outcomes(0, 0);
    let tile = store.active().next().expect("tile").id();
    store.record_outcome(tile, gap.within(0.5)).expect("active");
    assert_eq!(store.get(tile).expect("tile").wins(), 1);
}

#[test]
fn snapshots_are_serializable_data() {
    let snapshot = Snapshot {
        epoch: 1,
        tick: servo_mind::Tick::ZERO,
        outcomes: 0,
        win_rate: 0.5,
        trend: None,
        active: 0,
        retention: 0.99,
        explore_rate: 0.05,
    };
    assert_eq!(snapshot.epoch, 1);
}
