//! Choosing a tile, addressing scopes by name, and configuring the servo.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{Candidate, Confidence, FeedbackProcessor, Params, Rng, Servo, Store, TileId};
use {criterion as _, proptest as _, serde_json as _};

fn store(explore_rate: f64) -> Store<&'static str> {
    let mut store = Store::new(Params {
        explore_rate,
        ..Params::default()
    })
    .expect("valid");
    let root = store.root_scope();
    let a = store.agent("a");
    for payload in ["x", "y", "z"] {
        store
            .admit(Candidate::new("job", root, a, payload))
            .expect("valid ids");
    }
    let ids: Vec<TileId> = store
        .candidates("job", root)
        .iter()
        .map(|tile| tile.id())
        .collect();
    let best = store
        .candidates("job", root)
        .iter()
        .find(|tile| *tile.payload() == "y")
        .expect("seeded")
        .id();
    for _ in 0..50 {
        store.record_outcome(best, true).expect("active");
    }
    for id in ids.iter().filter(|id| **id != best) {
        store.record_outcome(*id, false).expect("active");
    }
    store
}

#[test]
fn choose_returns_the_strongest_candidate_when_not_exploring() {
    let store = store(0.0);
    let root = store.root_scope();
    let mut rng = Rng::seed(1);
    for _ in 0..20 {
        let chosen = store
            .choose("job", root, &mut rng)
            .expect("candidates")
            .id();
        assert_eq!(chosen, store.best("job", root).expect("best").id());
        assert_eq!(store.get(chosen).expect("tile").payload(), &"y");
    }
}

#[test]
fn choose_explores_at_the_configured_rate() {
    let store = store(1.0);
    let root = store.root_scope();
    let mut rng = Rng::seed(1);
    let ids: Vec<TileId> = store
        .candidates("job", root)
        .iter()
        .map(|tile| tile.id())
        .collect();
    let mut seen = [false; 3];
    for _ in 0..200 {
        let chosen = store
            .choose("job", root, &mut rng)
            .expect("candidates")
            .id();
        let index = ids
            .iter()
            .position(|id| *id == chosen)
            .expect("a candidate");
        seen[index] = true;
    }
    assert!(
        seen.iter().all(|saw| *saw),
        "every candidate gets tried: {seen:?}"
    );
}

#[test]
fn choose_has_nothing_to_offer_for_an_unknown_job() {
    let store = store(0.5);
    let mut rng = Rng::seed(3);
    assert!(
        store
            .choose("nothing-here", store.root_scope(), &mut rng)
            .is_none()
    );
}

#[test]
fn a_lower_bound_is_harsher_than_a_rate_on_small_samples() {
    let mut store = Store::new(Params::default()).expect("valid");
    let root = store.root_scope();
    let a = store.agent("a");
    let lucky = store
        .admit(Candidate::new("job", root, a, 4))
        .expect("ids")
        .id()
        .expect("admitted");
    let steady = store
        .admit(Candidate::new("job", root, a, 30))
        .expect("ids")
        .id()
        .expect("admitted");
    for _ in 0..4 {
        store.record_outcome(lucky, true).expect("active");
    }
    for _ in 0..30 {
        store.record_outcome(steady, true).expect("active");
    }
    let (retention, now) = (store.params().retention, store.now());
    let (lucky, steady) = (
        store.get(lucky).expect("tile"),
        store.get(steady).expect("tile"),
    );
    let (lucky_rate, steady_rate) = (
        lucky.strength(retention, now),
        steady.strength(retention, now),
    );
    assert!(
        lucky_rate > 0.75 && steady_rate > 0.95,
        "both records look good: {lucky_rate:.2}, {steady_rate:.2}"
    );
    assert!(
        lucky.lower_bound(retention, now, Confidence::P95)
            < steady.lower_bound(retention, now, Confidence::P95) - 0.3,
        "but the lucky tile's evidence allows a much worse rate"
    );

    let untried = store
        .admit(Candidate::new("job", root, a, 5))
        .expect("ids")
        .id()
        .expect("admitted");
    assert_eq!(
        store
            .get(untried)
            .expect("tile")
            .lower_bound(retention, now, Confidence::P95),
        0.5,
        "no evidence is neutral"
    );
}

#[test]
fn scopes_can_be_addressed_by_string_literals() {
    let mut store = Store::<u8>::new(Params::default()).expect("valid");
    let by_names = store
        .scope_from_names(&["work", "email", "triage"])
        .expect("valid names");
    let by_path = store
        .scope_from_path(&["work".to_owned(), "email".to_owned(), "triage".to_owned()])
        .expect("valid names");
    assert_eq!(by_names, by_path);
    assert_eq!(
        store.scope_path(by_names).expect("scope"),
        ["work", "email", "triage"]
    );
    assert_eq!(
        store.scope_from_names(&[]).expect("root"),
        store.root_scope()
    );
}

#[test]
fn the_servo_stays_inside_the_ranges_it_is_given() {
    let processor = FeedbackProcessor::default()
        .with_retention_range([0.975, 0.985])
        .with_explore_range([0.1, 0.2]);
    assert_eq!(processor.retention_range, [0.975, 0.985]);
    assert_eq!(processor.explore_range, [0.1, 0.2]);

    // The servo only moves a parameter when it has a reason to, so start
    // inside the ranges.
    let mut store = Store::new(Params {
        retention: 0.98,
        explore_rate: 0.15,
        ..Params::default()
    })
    .expect("valid");
    let root = store.root_scope();
    let a = store.agent("a");
    // Pinned, because a run of failures would otherwise get it swept.
    let tile = store
        .admit(Candidate::new("job", root, a, 0).pin())
        .expect("ids")
        .id()
        .expect("admitted");
    let mut servo = Servo::new(processor);
    // Long runs of success and of failure push the servo to both ends of its range.
    for round in 0..6 {
        let success = round % 2 == 0;
        for _ in 0..300 {
            store.record_outcome(tile, success).expect("active");
            servo.cycle(&mut store).expect("valid");
        }
        assert!(
            (0.975..=0.985).contains(&store.params().retention),
            "{}",
            store.params().retention
        );
        assert!(
            (0.1..=0.2).contains(&store.params().explore_rate),
            "{}",
            store.params().explore_rate
        );
    }
}
