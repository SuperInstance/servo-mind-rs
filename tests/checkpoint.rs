//! Compaction: a checkpoint replaces the log without changing the store.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{Candidate, Event, Params, Status, Store, TileId};
use {criterion as _, proptest as _, serde_json as _};

fn exercised() -> Store<String> {
    let mut store = Store::new(Params {
        seed_phase: 2,
        ..Params::default()
    })
    .expect("valid");
    let root = store.root_scope();
    let kitchen = store.scope("kitchen", root).expect("root exists");
    let basement = store.scope("basement", kitchen).expect("kitchen exists");
    let a = store.agent("a");
    let one = store
        .admit(Candidate::new(
            "extinguisher",
            kitchen,
            a,
            "water".to_owned(),
        ))
        .expect("ids")
        .id()
        .expect("admitted");
    for _ in 0..30 {
        store.record_outcome(one, true).expect("active");
    }
    store.advance(100);
    let two = store
        .admit(Candidate::new("extinguisher", kitchen, a, "powder".to_owned()).falsifies([one]))
        .expect("ids")
        .id()
        .expect("admitted");
    store.record_outcome(two, false).expect("active");
    store
        .admit(Candidate::new("lamp", basement, a, "bulb".to_owned()).pin())
        .expect("ids");
    store
        .fold(basement, "the basement".to_owned())
        .expect("valid");
    store.sweep();
    store
        .set_params(Params {
            retention: 0.995,
            seed_phase: 2,
            ..Params::default()
        })
        .expect("valid");
    store.advance(3);
    store
}

#[test]
fn compacting_preserves_the_store_exactly() {
    let mut store = exercised();
    let before = store.fingerprint();
    let now = store.now();
    let events = store.events().len();
    assert_eq!(store.compact(), events, "every event was replaced");
    assert_eq!(
        store.events().len(),
        2,
        "a parameters event and a checkpoint"
    );
    assert_eq!(store.fingerprint(), before);
    assert_eq!(store.now(), now, "a checkpoint does not advance the clock");
    assert_eq!(store.summary().events, 2);
}

#[test]
fn a_compacted_log_replays_to_the_same_store() {
    let mut store = exercised();
    store.compact();
    let rebuilt = Store::replay(store.events()).expect("a compacted log replays");
    assert_eq!(rebuilt.fingerprint(), store.fingerprint());
    assert_eq!(
        rebuilt.events(),
        store.events(),
        "and keeps the compacted log"
    );
}

#[test]
fn events_after_a_checkpoint_replay_including_the_checkpoint() {
    let mut store = exercised();
    store.compact();
    let root = store.root_scope();
    let a = store.agent("late");
    let late = store
        .admit(Candidate::new("late-job", root, a, "late".to_owned()))
        .expect("ids")
        .id()
        .expect("admitted");
    store.record_outcome(late, true).expect("active");
    store.advance(5);
    store.sweep();

    let rebuilt = Store::replay(store.events()).expect("replays");
    assert_eq!(rebuilt.fingerprint(), store.fingerprint());
    assert_eq!(rebuilt.get(late).map(servo_mind::Tile::wins), Some(1));
    assert_eq!(rebuilt.summary().events as usize, rebuilt.events().len());
}

#[test]
fn compacting_twice_is_stable() {
    let mut store = exercised();
    store.compact();
    let once = store.fingerprint();
    store.compact();
    assert_eq!(store.events().len(), 2);
    assert_eq!(store.fingerprint(), once);
}

#[test]
fn the_store_keeps_working_after_compaction() {
    let mut store = exercised();
    store.compact();
    let root = store.root_scope();
    let kitchen = store.scope("kitchen", root).expect("exists");
    let a = store.agent("a");
    // The seed phase count survived, so the next claim for a filled job needs a disproof.
    let verdict = store
        .admit(Candidate::new(
            "extinguisher",
            kitchen,
            a,
            "halon".to_owned(),
        ))
        .expect("ids");
    assert!(verdict.is_rejected(), "{verdict}");
    // Lookups still see the tiles that were admitted before the checkpoint.
    assert_eq!(
        store.candidates("extinguisher", kitchen).len(),
        1,
        "water was superseded, powder is active"
    );
    let basement = store
        .scope_from_path(&["kitchen".to_owned(), "basement".to_owned()])
        .expect("path");
    assert!(store.best("lamp", basement).is_some());
    // The recent-outcome window survived too.
    assert_eq!(store.recent_outcomes().count(), 31);
}

#[test]
fn a_corrupt_checkpoint_is_refused() {
    let mut store = exercised();
    store.compact();
    let log = store.events().to_vec();
    let Event::Checkpoint(checkpoint) = &log[1] else {
        panic!("the second event is a checkpoint");
    };
    let mut edited = checkpoint.clone();
    edited.tiles.swap(0, 1);
    let error = Store::replay(&[log[0].clone(), Event::Checkpoint(edited)]).unwrap_err();
    assert_eq!(
        error,
        servo_mind::Error::Replay {
            at: 1,
            reason: "tile identifiers are out of order"
        }
    );

    let mut edited = checkpoint.clone();
    edited.scopes[0].parent = Some(servo_mind::ScopeId::from_raw(1));
    let error = Store::replay(&[log[0].clone(), Event::Checkpoint(edited)]).unwrap_err();
    assert_eq!(
        error,
        servo_mind::Error::Replay {
            at: 1,
            reason: "the root scope has a parent"
        }
    );
}

#[test]
fn a_log_must_still_start_with_parameters() {
    let mut store = exercised();
    store.compact();
    let log = store.events().to_vec();
    let error = Store::<String>::replay(&log[1..]).unwrap_err();
    assert!(matches!(error, servo_mind::Error::Replay { at: 0, .. }));
}

#[test]
fn tombstones_survive_compaction_and_the_sweep_does_not_touch_them() {
    let mut store = Store::new(Params {
        seed_phase: 0,
        ..Params::default()
    })
    .expect("valid");
    let root = store.root_scope();
    let a = store.agent("a");
    let dud = store
        .admit(Candidate::new("job", root, a, "dud".to_owned()))
        .expect("ids")
        .id()
        .expect("admitted");
    for _ in 0..6 {
        store.record_outcome(dud, false).expect("active");
    }
    store.sweep();
    assert!(matches!(
        store.get(dud).unwrap().status(),
        Status::Dead { .. }
    ));
    store.compact();
    assert!(matches!(
        store.get(dud).unwrap().status(),
        Status::Dead { .. }
    ));
    let rediscovered = store
        .admit(Candidate::new("job", root, a, "dud".to_owned()))
        .expect("ids");
    assert!(
        matches!(rediscovered.path(), Some(servo_mind::Path::Rediscovered { predecessor }) if *predecessor == dud)
    );
    let _ = TileId::from_raw(0);
}
