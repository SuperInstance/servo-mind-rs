//! A crafted event log must not be able to crash the store.

//! The crate promises that no input makes a public function panic, and
//! `Store::replay` is the door every untrusted log comes through. This is
//! the case that promise was broken in: an `Admit` event naming a tile the
//! store never issued indexed straight into the tile list.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{AgentId, Error, Event, Params, ScopeId, Store, TileId, TileKind};
use {criterion as _, proptest as _, serde_json as _};

/// A log whose `Admit` cites a tile that was never admitted.
fn crafted() -> Vec<Event<String>> {
    vec![
        Event::Params {
            params: Params::default(),
        },
        Event::Scope {
            name: "kitchen".to_owned(),
            parent: Some(ScopeId::from_raw(0)),
        },
        Event::Agent {
            name: "a".to_owned(),
            home: None,
        },
        Event::Admit {
            job: "greet".to_owned(),
            scope: ScopeId::from_raw(1),
            origin: AgentId::from_raw(0),
            payload: "hello".to_owned(),
            lineage: None,
            kind: TileKind::Claim,
            // The store holds one tile at most, and this names a thousandth.
            supersedes: vec![TileId::from_raw(9999)],
            pinned: false,
        },
    ]
}

#[test]
fn a_log_citing_a_tile_that_does_not_exist_is_rejected_not_a_panic() {
    let log = crafted();
    let outcome = std::panic::catch_unwind(|| Store::<String>::replay(&log));
    let result = outcome.expect("replaying a crafted log must not panic");
    assert!(
        matches!(result, Err(Error::Replay { .. })),
        "a log that cites a tile that is not there is refused: {result:?}"
    );
}

#[test]
fn a_log_citing_an_unknown_tile_names_the_position() {
    let log = crafted();
    let error = Store::<String>::replay(&log).unwrap_err();
    assert_eq!(
        error,
        Error::Replay {
            at: 3,
            reason: "unknown tile",
        }
    );
}
