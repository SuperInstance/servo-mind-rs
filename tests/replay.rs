//! Event sourcing: replay, fingerprints, and log validation.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{Candidate, Error, Event, Params, Store, TileId};
use {criterion as _, proptest as _, serde_json as _};

fn exercised() -> Store<String> {
    let mut store = Store::new(Params::default()).expect("valid");
    let root = store.root_scope();
    let kitchen = store.scope("kitchen", root).expect("root exists");
    let a = store.agent("a");
    let b = store.agent("b");
    for index in 0..6 {
        let previous: Vec<TileId> = store
            .candidates("greet", kitchen)
            .iter()
            .map(|tile| tile.id())
            .collect();
        store
            .admit(
                Candidate::new(
                    "greet",
                    kitchen,
                    if index % 2 == 0 { a } else { b },
                    format!("hello-{index}"),
                )
                .falsifies(previous),
            )
            .expect("valid ids");
    }
    for tile in store.active().map(servo_mind::Tile::id).collect::<Vec<_>>() {
        for success in [true, false, true] {
            store.record_outcome(tile, success).expect("active");
        }
    }
    store.advance(7);
    store.sweep();
    store
        .set_params(Params {
            retention: 0.995,
            ..Params::default()
        })
        .expect("valid");
    store.advance(3);
    store
}

#[test]
fn replay_rebuilds_an_identical_store() {
    let store = exercised();
    let rebuilt = Store::replay(store.events()).expect("a log the store produced replays");
    assert_eq!(rebuilt.fingerprint(), store.fingerprint());
    assert_eq!(rebuilt.now(), store.now());
    assert_eq!(
        rebuilt.events(),
        store.events(),
        "the replayed store keeps the same log"
    );
    assert_eq!(rebuilt.active_count(), store.active_count());
    assert_eq!(rebuilt.params(), store.params());
}

#[test]
fn two_stores_given_the_same_events_agree() {
    let a = exercised();
    let b = exercised();
    assert_eq!(
        a.fingerprint(),
        b.fingerprint(),
        "determinism: no wall clock, no random hashing"
    );
}

#[test]
fn replay_survives_a_round_trip_through_clone_and_vec() {
    let store = exercised();
    let log: Vec<Event<String>> = store.events().to_vec();
    let rebuilt = Store::replay(&log).expect("valid log");
    assert_eq!(rebuilt.fingerprint(), store.fingerprint());
}

#[test]
fn an_edited_log_is_rejected_with_a_position() {
    let store = exercised();
    let log = store.events().to_vec();

    // Dropping the first event removes the parameters.
    let error = Store::<String>::replay(&log[1..]).unwrap_err();
    assert_eq!(
        error,
        Error::Replay {
            at: 0,
            reason: "log does not start with a parameters event"
        }
    );

    // Reordering an outcome before its admission references an unknown tile.
    let mut edited = log.clone();
    let outcome = edited
        .iter()
        .position(|event| matches!(event, Event::Outcome { .. }))
        .expect("there are outcomes");
    let admit = edited
        .iter()
        .position(|event| matches!(event, Event::Admit { .. }))
        .expect("there are admissions");
    edited.swap(outcome, admit);
    let error = Store::<String>::replay(&edited).unwrap_err();
    assert!(
        matches!(error, Error::Replay { at, .. } if at == admit),
        "{error}"
    );

    // A sweep that names a tile which is not active is rejected.
    let mut edited = log.clone();
    let first_tile = TileId::from_raw(0);
    edited.push(Event::Sweep {
        dead: vec![(first_tile, servo_mind::Cause::Stale)],
    });
    let error = Store::<String>::replay(&edited).unwrap_err();
    assert!(
        matches!(
            error,
            Error::Replay {
                reason: "tile is not active",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn an_empty_log_is_not_replayable() {
    let error = Store::<u8>::replay(&[]).unwrap_err();
    assert_eq!(
        error,
        Error::Replay {
            at: 0,
            reason: "log does not start with a parameters event"
        }
    );
}

#[test]
fn invalid_parameters_are_rejected_up_front_and_on_replay() {
    let error = Store::<u8>::new(Params {
        retention: 1.5,
        ..Params::default()
    })
    .unwrap_err();
    assert_eq!(
        error,
        Error::InvalidParams {
            param: "retention",
            value: 1.5
        }
    );
    let error = Store::<u8>::new(Params {
        explore_rate: -0.1,
        ..Params::default()
    })
    .unwrap_err();
    assert_eq!(
        error,
        Error::InvalidParams {
            param: "explore_rate",
            value: -0.1
        }
    );

    let log = vec![Event::Params {
        params: Params {
            min_evidence: -1.0,
            ..Params::default()
        },
    }];
    let error = Store::<u8>::replay(&log).unwrap_err();
    assert_eq!(
        error,
        Error::Replay {
            at: 0,
            reason: "invalid parameters"
        }
    );
}

#[test]
fn every_mutation_advances_the_clock_exactly_once() {
    let mut store = Store::<u8>::new(Params {
        seed_phase: 0,
        ..Params::default()
    })
    .expect("valid");
    assert_eq!(
        store.now().get(),
        1,
        "the initial parameters event is the first tick"
    );
    let root = store.root_scope();
    let before = store.now().get();
    let scope = store.scope("s", root).expect("root exists");
    assert_eq!(store.now().get(), before + 1);
    assert_eq!(
        store.scope("s", root).expect("root exists"),
        scope,
        "idempotent"
    );
    assert_eq!(
        store.now().get(),
        before + 1,
        "and it logged nothing the second time"
    );
    let a = store.agent("a");
    store
        .admit(Candidate::new("j", scope, a, 0))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let before = store.now().get();
    store
        .admit(Candidate::new("j", scope, a, 1))
        .expect("valid ids");
    assert_eq!(store.now().get(), before, "a rejection is not an event");
    store.advance(10);
    assert_eq!(store.now().get(), before + 10);
    assert_eq!(
        store.events().len() as u64,
        store.now().get(),
        "one event per tick"
    );
}
