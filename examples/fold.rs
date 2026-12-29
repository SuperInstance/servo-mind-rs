//! Rooms folding into tiles and back.
//!
//! Run with `cargo run --example fold`.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{Candidate, Store, TileKind};
use {criterion as _, proptest as _, serde_json as _};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut store = Store::new(servo_mind::Params::default())?;
    let root = store.root_scope();
    let builder = store.agent("builder");

    // A chamber with a purpose, and some tiles inside it.
    let safety = store.scope("fire-safety", root)?;
    for payload in ["extinguisher", "blanket", "alarm"] {
        store.admit(Candidate::new("equipment", safety, builder, payload))?;
    }
    let basement = store.scope("basement", safety)?;
    store.admit(Candidate::new("storage", basement, builder, "crates"))?;
    println!(
        "tiles in fire-safety: {}",
        store.candidates("equipment", safety).len()
    );
    println!(
        "fire-safety is a chamber whose job is its name: {}",
        store.scope_name(safety)?
    );

    // Collapse the basement into a tile that lives one floor up.
    let handle = store.fold(basement, "everything in the basement")?;
    let tile = store.get(handle).ok_or("folded")?;
    println!(
        "\nfolded basement into {handle}: job={:?}, kind={:?}, pinned={}",
        tile.job(),
        tile.kind(),
        tile.pinned()
    );
    println!(
        "it is now a candidate for the job \"basement\" in fire-safety: {:?}",
        store.best("basement", safety).map(servo_mind::Tile::id)
    );

    // Zoom back in: nothing moved.
    let chamber = store.unfold(handle)?;
    println!(
        "unfolded {handle} back into {:?} ({} tiles still inside)",
        chamber,
        store.candidates("storage", basement).len()
    );
    assert_eq!(chamber, basement);

    // Folding is how a whole workspace becomes one thing at the next scale up.
    let safety_handle = store.fold(safety, "everything for fire safety")?;
    println!(
        "\nfolded fire-safety into {safety_handle}, which lives at the root as {:?}",
        store.get(safety_handle).map(|t| (t.job(), t.kind()))
    );
    assert_eq!(
        store.get(safety_handle).map(servo_mind::Tile::kind),
        Some(TileKind::FoldedScope { scope: safety })
    );
    Ok(())
}
