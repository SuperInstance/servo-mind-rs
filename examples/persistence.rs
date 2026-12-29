//! Saving a store to disk, loading it back, and keeping the file small.
//!
//! Run it with `cargo run --features serde --example persistence`.
//!
//! A store is its event log. With the `serde` feature every event serializes,
//! so persisting a store is writing a [`LogFile`] to a file, and loading it
//! is replaying the envelope. The log is also the audit trail: it says which
//! agent claimed what, when, and on what evidence.
//!
//! A long-lived store accumulates events, and most of them describe tiles
//! that no longer matter. [`Store::compact`] replaces the log with the
//! store's current state, a checkpoint, which replay accepts anywhere a
//! sequence of events would have led to the same state. The raw counts,
//! tombstones, and parameters all survive; only the history is let go of.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

#[cfg(feature = "serde")]
use serde as _;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::Path;
use {criterion as _, proptest as _};

use servo_mind::{Candidate, LogFile, Params, Rng, Servo, Store, TileId};

/// Writes `text` to `path` so that a crash cannot leave half a log behind.
///
/// The bytes go to a temporary file in the same directory, are flushed to
/// the disk with `sync_all`, and only then renamed over `path`. The rename
/// is atomic, so a reader sees either the old log or the new one, never a
/// mixture of the two.
fn write_atomically(path: &Path, text: &str) {
    let mut name = path
        .file_name()
        .map_or_else(|| OsStr::new("store").to_os_string(), OsStr::to_os_string);
    name.push(".tmp");
    let temporary = path.with_file_name(name);
    {
        let mut file = fs::File::create(&temporary).expect("a temporary file beside the log");
        file.write_all(text.as_bytes())
            .expect("the bytes are written");
        file.sync_all().expect("the bytes reach the disk");
    }
    fs::rename(&temporary, path).expect("the temporary file replaces the log");
}

fn main() {
    let path = std::env::temp_dir().join("servo-mind-persistence.json");
    let mut store = Store::<String>::new(Params::default()).expect("default parameters are valid");
    let root = store.root_scope();
    let agent = store.agent("router");
    for model in ["frontier", "mid", "small"] {
        store
            .admit(Candidate::new("summarize", root, agent, model.to_owned()))
            .expect("valid ids");
    }
    let mut servo = Servo::default();
    let mut rng = Rng::seed(2);
    for request in 0..3_000 {
        let tile = match store.choose("summarize", root, &mut rng) {
            Some(tile) => tile.id(),
            None => store
                .admit(Candidate::new("summarize", root, agent, "mid".to_owned()))
                .expect("ids")
                .id()
                .expect("a swept model is rediscovered"),
        };
        store
            .record_outcome(tile, request % 3 != 0)
            .expect("active");
        if request % 100 == 99 {
            servo.cycle(&mut store).expect("valid parameters");
        }
    }

    let text =
        serde_json::to_string_pretty(&LogFile::from_store(&store)).expect("every event serializes");
    write_atomically(&path, &text);
    let full = fs::metadata(&path).expect("written").len();
    println!(
        "A store after 3,000 requests: {} events, a {} KB file.",
        store.events().len(),
        full / 1024
    );

    // Load it back the way a process would on start-up.
    let text = fs::read_to_string(&path).expect("the file is there");
    let log: LogFile<String> = serde_json::from_str(&text).expect("a well-formed log");
    let loaded = log.replay().expect("a log this crate wrote replays");
    assert_eq!(
        loaded.fingerprint(),
        store.fingerprint(),
        "the same store, bit for bit"
    );

    // Compaction: the same store in two events.
    let replaced = store.compact();
    let text =
        serde_json::to_string_pretty(&LogFile::from_store(&store)).expect("every event serializes");
    write_atomically(&path, &text);
    let compact = fs::metadata(&path).expect("written").len();
    println!(
        "Compaction replaced {replaced} events with {} and shrank the file to {} KB ({}% of its size).",
        store.events().len(),
        compact / 1024,
        compact * 100 / full
    );
    let text = fs::read_to_string(&path).expect("the file is there");
    let log: LogFile<String> = serde_json::from_str(&text).expect("a well-formed log");
    let loaded = log.replay().expect("a checkpoint replays");
    assert_eq!(
        loaded.fingerprint(),
        store.fingerprint(),
        "and nothing about the store changed"
    );
    assert_eq!(
        loaded
            .best("summarize", root)
            .map(|tile| tile.payload().clone()),
        store
            .best("summarize", root)
            .map(|tile| tile.payload().clone())
    );

    // The compacted store keeps working: this is where the next process takes over.
    let tile: TileId = loaded.best("summarize", root).expect("a best model").id();
    let mut loaded = loaded;
    loaded.record_outcome(tile, true).expect("active");
    println!(
        "The loaded store is live again: {} wins on its strongest model.",
        loaded.get(tile).expect("tile").wins()
    );
    println!("Everything here wrote to {}.", path.display());
}
