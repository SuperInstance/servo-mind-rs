//! Blind spots, desires, and the prober's exploration.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{BlindSpot, Candidate, Desire, Hunger, Params, ProbeTarget, Prober, Store};
use {criterion as _, proptest as _, serde_json as _};

fn fresh_store() -> Store<&'static str> {
    let mut store = Store::new(Params {
        seed_phase: 5,
        ..Params::default()
    })
    .expect("valid");
    let root = store.root_scope();
    let a = store.agent("a");
    for index in 0..3 {
        store
            .admit(Candidate::new("contested", root, a, ["x", "y", "z"][index]))
            .expect("valid ids");
    }
    let empty = store.scope("empty", root).expect("root exists");
    let _ = empty;
    store
}

#[test]
fn blind_spots_cover_boundary_coverage_and_consistency() {
    let store = fresh_store();
    let spots = store.blind_spots();
    let boundaries = spots
        .iter()
        .filter(|spot| matches!(spot.target, ProbeTarget::Boundary(_)))
        .count();
    let coverage = spots
        .iter()
        .filter(|spot| matches!(spot.target, ProbeTarget::Coverage(_)))
        .count();
    let consistency = spots
        .iter()
        .filter(|spot| matches!(spot.target, ProbeTarget::Consistency { .. }))
        .count();
    assert_eq!(boundaries, 3);
    assert_eq!(coverage, 1, "the empty room");
    assert_eq!(consistency, 1, "three tiles compete for one job");
    assert!(
        spots
            .iter()
            .all(|spot| (0.0..=1.0).contains(&spot.uncertainty))
    );
}

#[test]
fn an_untried_tile_is_more_uncertain_than_a_tried_one() {
    let mut store = fresh_store();
    let root = store.root_scope();
    let a = store.agent("a");
    let untried = store
        .admit(Candidate::new("solo", root, a, "u"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let tried = store
        .admit(Candidate::new("other", root, a, "t"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    for _ in 0..50 {
        store.record_outcome(tried, true).expect("active");
    }
    let uncertainty = |target: ProbeTarget| {
        store
            .blind_spots()
            .into_iter()
            .find(|spot| spot.target == target)
            .expect("listed")
            .uncertainty
    };
    assert!(
        uncertainty(ProbeTarget::Boundary(untried)) > uncertainty(ProbeTarget::Boundary(tried))
    );
}

#[test]
fn a_resolved_contest_stops_being_a_blind_spot() {
    let mut store = fresh_store();
    let root = store.root_scope();
    let tiles: Vec<_> = store
        .candidates("contested", root)
        .iter()
        .map(|tile| tile.id())
        .collect();
    for _ in 0..40 {
        store.record_outcome(tiles[0], true).expect("active");
    }
    for tile in &tiles[1..] {
        for _ in 0..10 {
            store.record_outcome(*tile, false).expect("active");
        }
    }
    store.sweep();
    let contested = store.blind_spots().into_iter().any(
        |spot| matches!(spot.target, ProbeTarget::Consistency { job, .. } if job == "contested"),
    );
    assert!(
        !contested,
        "once the losers are discredited nothing is contested"
    );
}

#[test]
fn without_exploration_the_hungriest_spot_wins_and_ties_are_stable() {
    let store = fresh_store();
    let desire = Hunger::default();
    let mut prober = Prober::seed(7);
    let first = prober.next(&store, &desire).expect("blind spots exist");
    for _ in 0..10 {
        assert_eq!(prober.next(&store, &desire), Some(first.clone()));
    }
    // Three untried boundaries score 0.5 each; the first by identifier wins.
    assert!(matches!(first.target, ProbeTarget::Boundary(_)));
    assert!(first.score > 0.3, "above the empty room's score");
}

#[test]
fn a_custom_desire_can_prefer_coverage() {
    struct CoverageOnly;
    impl<P> Desire<P> for CoverageOnly {
        fn hunger(&self, spot: &BlindSpot, _store: &Store<P>) -> f64 {
            if matches!(spot.target, ProbeTarget::Coverage(_)) {
                1.0
            } else {
                0.0
            }
        }
    }
    let store = fresh_store();
    let probe = Prober::seed(1)
        .next(&store, &CoverageOnly)
        .expect("blind spots exist");
    assert!(matches!(probe.target, ProbeTarget::Coverage(_)));
}

#[test]
fn exploration_is_seeded_and_reproducible() {
    let mut store = fresh_store();
    store
        .set_params(Params {
            explore_rate: 1.0,
            ..Params::default()
        })
        .expect("valid");
    let desire = Hunger::default();
    let run = |prober: &mut Prober| {
        (0..8)
            .map(|_| {
                prober
                    .next(&store, &desire)
                    .expect("blind spots exist")
                    .target
            })
            .collect::<Vec<_>>()
    };
    let a = run(&mut Prober::seed(3));
    let b = run(&mut Prober::seed(3));
    let c = run(&mut Prober::seed(4));
    assert_eq!(a, b, "the same seed explores the same way");
    assert_ne!(a, c, "a different seed explores differently");
}

#[test]
fn a_store_with_no_blind_spots_yields_no_probe() {
    // A store whose only scope is the root holding one tried tile: a boundary
    // always exists for an active claim, so the only blind-spot-free store is
    // an empty one with no child scopes.
    let store = Store::<u8>::new(Params::default()).expect("valid");
    assert_eq!(Prober::default().next(&store, &Hunger::default()), None);
}

#[test]
fn a_job_with_one_way_of_being_done_is_uncontested() {
    let mut store = Store::new(Params::default()).expect("valid");
    let root = store.root_scope();
    let a = store.agent("a");
    let only = store
        .admit(Candidate::new("deploy", root, a, "script"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let spots = store.blind_spots();
    assert!(
        spots.iter().any(|spot| matches!(
            spot.target,
            ProbeTarget::Uncontested { ref job, scope } if job == "deploy" && scope == root
        )),
        "{spots:?}"
    );

    // A second way to do the job ends the monopoly: now the job is contested.
    store
        .admit(Candidate::new("deploy", root, a, "container").falsifies([only]))
        .expect("valid ids");
    assert!(
        !store
            .blind_spots()
            .iter()
            .any(|spot| matches!(spot.target, ProbeTarget::Uncontested { .. }))
    );

    // A folded scope is a handle, not a claim, and is never a blind spot.
    let archive = store.scope("archive", root).expect("root exists");
    store.fold(archive, "folded").expect("valid");
    assert!(!store.blind_spots().iter().any(
        |spot| matches!(spot.target, ProbeTarget::Uncontested { ref job, .. } if job == "archive")
    ));
}

#[test]
fn an_uncontested_job_scores_between_a_boundary_and_the_empty_room() {
    let mut store = Store::new(Params::default()).expect("valid");
    let root = store.root_scope();
    let a = store.agent("a");
    store
        .admit(Candidate::new("lone-job", root, a, "x"))
        .expect("valid ids");
    let spot = store
        .blind_spots()
        .into_iter()
        .find(|spot| matches!(spot.target, ProbeTarget::Uncontested { .. }))
        .expect("the job is uncontested");
    assert_eq!(
        spot.uncertainty, 1.0,
        "nothing is known about the alternative"
    );
    assert_eq!(Hunger::default().hunger(&spot, &store), 0.4);
}
