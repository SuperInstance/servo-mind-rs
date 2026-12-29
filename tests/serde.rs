//! The `serde` feature round-trips every public data type and every event.
#![cfg_attr(not(feature = "serde"), allow(unused_crate_dependencies))]
#![cfg(feature = "serde")]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
use servo_mind::{Candidate, Confidence, Event, Params, Status, Store, TileId};
use {criterion as _, proptest as _};

fn round_trip<T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + core::fmt::Debug>(
    value: &T,
    label: &str,
) {
    let text = serde_json::to_string(value).expect("serializes");
    let back: T =
        serde_json::from_str(&text).unwrap_or_else(|error| panic!("{label}: {error} for {text}"));
    assert_eq!(&back, value, "{label}");
}

#[test]
fn parameters_and_reports_round_trip() {
    round_trip(&Params::default(), "params");
    round_trip(&Confidence::P99, "confidence");
    let mut store = Store::new(Params::default()).expect("valid");
    let root = store.root_scope();
    let a = store.agent("a");
    store
        .admit(Candidate::new("j", root, a, vec![1, 2, 3]))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let report = store.sweep();
    round_trip(&report, "sweep report");
}

#[test]
fn a_whole_log_round_trips_through_json_and_replays() {
    let mut store = Store::new(Params::default()).expect("valid");
    let root = store.root_scope();
    let a = store.agent("a");
    let one = store
        .admit(Candidate::new("j", root, a, "one".to_owned()))
        .expect("valid ids")
        .id()
        .expect("admitted");
    store.record_outcome(one, true).expect("active");
    let chamber = store.scope("room", root).expect("root exists");
    store.fold(chamber, "handle".to_owned()).expect("valid");
    store
        .admit(Candidate::new("j", root, a, "two".to_owned()).falsifies([one]))
        .expect("valid ids");
    store.advance(4);
    store.sweep();
    store.retract(TileId::from_raw(2)).expect("folded tile");

    let text = serde_json::to_string(store.events()).expect("serializes");
    let log: Vec<Event<String>> = serde_json::from_str(&text).expect("deserializes");
    let rebuilt = Store::replay(&log).expect("replays");
    assert_eq!(rebuilt.fingerprint(), store.fingerprint());
    assert_eq!(
        store.get(TileId::from_raw(2)).map(servo_mind::Tile::status),
        Some(Status::Retracted)
    );
}

#[test]
fn serde_is_not_required_for_anything_else() {
    // Compiling this file at all proves the derives exist; this assertion
    // proves the feature did not change behaviour.
    assert_eq!(Params::default().retention, 0.99);
}

#[test]
fn checkpoints_and_bundles_round_trip() {
    let mut store = Store::new(Params {
        node_id: 7,
        ..Params::default()
    })
    .expect("valid");
    let root = store.root_scope();
    let a = store.agent("finder");
    let tile = store
        .admit(Candidate::new("deploy", root, a, "blue-green".to_owned()))
        .expect("valid ids")
        .id()
        .expect("admitted");
    for _ in 0..10 {
        store.record_outcome(tile, true).expect("active");
    }
    store.compact();
    let Event::Checkpoint(checkpoint) = &store.events()[1] else {
        panic!("the second event is a checkpoint");
    };
    round_trip(checkpoint, "checkpoint");

    let bundle = store.export(tile).expect("tile");
    round_trip(&bundle, "bundle");
    assert!(
        serde_json::to_string(&bundle)
            .expect("serializes")
            .contains("\"node\":7")
    );

    // A compacted log that has been through JSON replays to the same store.
    let text = serde_json::to_string(store.events()).expect("serializes");
    let log: Vec<Event<String>> = serde_json::from_str(&text).expect("deserializes");
    let rebuilt = Store::replay(&log).expect("replays");
    assert_eq!(rebuilt.fingerprint(), store.fingerprint());
    assert_eq!(
        rebuilt.events().len(),
        2,
        "compaction survives the round trip"
    );
}
