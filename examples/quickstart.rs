//! The front-page example: a store that admits, learns, replaces, and forgets.
//!
//! Run with `cargo run --example quickstart`.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{Candidate, Params, Path, Rejection, Store};
use {criterion as _, proptest as _, serde_json as _};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut store = Store::new(Params::default())?;
    let kitchen = store.scope("kitchen", store.root_scope())?;
    let scout = store.agent("scout");

    // The seed phase admits the first claims without needing a disproof.
    let water = store
        .admit(Candidate::new("fire-extinguisher", kitchen, scout, "water"))?
        .id()
        .ok_or("the seed phase admits")?;
    println!(
        "admitted water as {water} via {:?}",
        store.get(water).map(servo_mind::Tile::status)
    );

    // Use it, and tell the store what happened.
    for worked in [true, true, false, true] {
        store.record_outcome(water, worked)?;
    }
    println!(
        "water: {} wins, {} losses",
        store.get(water).unwrap().wins(),
        store.get(water).unwrap().losses()
    );

    // A claim that only repeats an active tile is turned away.
    let repeat = store.admit(Candidate::new("fire-extinguisher", kitchen, scout, "water"))?;
    println!(
        "repeating water: {:?}",
        repeat.rejection().ok_or("should be rejected")?
    );
    assert!(matches!(
        repeat.rejection(),
        Some(Rejection::Restatement { .. })
    ));

    // A claim for the same job must name the tile it disproves.
    let powder = Candidate::new("fire-extinguisher", kitchen, scout, "powder").falsifies([water]);
    let powder = store.admit(powder)?.id().ok_or("falsification admits")?;
    println!(
        "admitted powder as {powder} via {:?}",
        Path::Falsifies(vec![water])
    );
    println!("water is now {:?}", store.get(water).unwrap().status());

    // Ask for the job, get whichever tile fills it best.
    let best = store
        .best("fire-extinguisher", kitchen)
        .ok_or("someone fills the job")?;
    println!(
        "best fire-extinguisher: {} ({})",
        best.payload(),
        best.job()
    );

    // The whole history is one log; replaying it gives the same store back.
    let events = store.events().to_vec();
    let rebuilt = Store::replay(&events)?;
    assert_eq!(rebuilt.fingerprint(), store.fingerprint());
    println!("replayed {} events into an identical store", events.len());
    Ok(())
}
