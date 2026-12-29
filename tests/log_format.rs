//! The versioned log envelope: round-trips, version mismatch, and truncation.
#![cfg_attr(not(feature = "serde"), allow(unused_crate_dependencies))]
#![cfg(feature = "serde")]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use servo_mind::{Candidate, Error, Event, LOG_FORMAT_VERSION, LogFile, Params, Store};
use {criterion as _, proptest as _, serde as _, serde_json as _};

fn store_with_history() -> Store<String> {
    let mut store = Store::new(Params::default()).expect("default parameters are valid");
    let root = store.root_scope();
    let agent = store.agent("tester");
    let tile = store
        .admit(Candidate::new(
            "summarize",
            root,
            agent,
            "small".to_string(),
        ))
        .expect("a fresh candidate is admitted")
        .id()
        .expect("an admission grants an id");
    store
        .record_outcome(tile, true)
        .expect("the tile is active");
    store.advance(5);
    store
}

#[test]
fn round_trip_preserves_the_store() {
    let store = store_with_history();
    let json = serde_json::to_string(&LogFile::from_store(&store)).expect("serializes");
    let back: LogFile<String> = serde_json::from_str(&json).expect("deserializes");
    assert_eq!(back.format_version, LOG_FORMAT_VERSION);
    let replayed = back.replay().expect("a log this build wrote replays");
    assert_eq!(replayed.fingerprint(), store.fingerprint());
}

#[test]
fn a_future_version_is_rejected_with_a_clear_error() {
    let store = store_with_history();
    let mut envelope = LogFile::from_store(&store);
    envelope.format_version = LOG_FORMAT_VERSION + 1;
    match envelope.replay() {
        Err(Error::Replay { at, reason }) => {
            assert_eq!(at, 0);
            assert_eq!(reason, "unsupported log format version");
        }
        Err(other) => panic!("expected a version-mismatch error, got {other:?}"),
        Ok(_) => panic!("expected a replay error, got a store"),
    }
}

#[test]
fn a_zero_version_is_rejected_too() {
    let store = store_with_history();
    let envelope = LogFile {
        format_version: 0,
        events: store.events().to_vec(),
    };
    assert!(matches!(
        envelope.replay(),
        Err(Error::Replay { at: 0, .. })
    ));
}

#[test]
fn a_truncated_file_is_an_error_not_a_panic() {
    let store = store_with_history();
    let json = serde_json::to_string(&LogFile::from_store(&store)).expect("serializes");
    // Every prefix of the file must fail to parse, never panic and never
    // produce a half-built store.
    for cut in [1, json.len() / 3, json.len() / 2, json.len() - 1] {
        let truncated = &json[..cut];
        assert!(serde_json::from_str::<LogFile<String>>(truncated).is_err());
    }
    // And an empty file is an error too.
    assert!(serde_json::from_str::<LogFile<String>>("").is_err());
}

#[test]
fn an_old_bare_event_log_still_replays() {
    // Logs written before the envelope existed are a bare JSON array of
    // events; the raw replay path is unchanged.
    let store = store_with_history();
    let events: Vec<Event<String>> = store.events().to_vec();
    let json = serde_json::to_string(&events).expect("serializes");
    let parsed: Vec<Event<String>> = serde_json::from_str(&json).expect("deserializes");
    let replayed = Store::replay(&parsed).expect("a bare log replays");
    assert_eq!(replayed.fingerprint(), store.fingerprint());
}
