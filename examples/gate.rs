//! The gate in action: every way in, and every way to be turned away.
//!
//! Run with `cargo run --example gate`.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{Admission, Candidate, Params, Path, Store};
use {criterion as _, proptest as _, serde_json as _};

fn show(label: &str, verdict: &Admission) {
    match verdict.path() {
        Some(Path::Seed) => println!("{label:<34} admitted (seed phase)"),
        Some(Path::Vacancy) => println!("{label:<34} admitted (vacancy)"),
        Some(Path::Falsifies(cited)) => println!("{label:<34} admitted (disproves {cited:?})"),
        Some(Path::Rediscovered { predecessor }) => {
            println!("{label:<34} admitted (rediscovered, was {predecessor})");
        }
        None => println!(
            "{label:<34} rejected: {}",
            verdict.rejection().unwrap().code()
        ),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut store = Store::new(Params {
        seed_phase: 0,
        ..Params::default()
    })?;
    let root = store.root_scope();
    let a = store.agent("alice");
    let b = store.agent("bob");

    let first = store.admit(Candidate::new("fire-extinguisher", root, a, "water"))?;
    show("first claim for the job", &first);
    let water = first.id().ok_or("admitted")?;

    show(
        "same claim again",
        &store.admit(Candidate::new("fire-extinguisher", root, b, "water"))?,
    );

    show(
        "new claim, no disproof cited",
        &store.admit(Candidate::new("fire-extinguisher", root, b, "powder"))?,
    );

    let elsewhere = store.scope("garage", root)?;
    let other = store.admit(Candidate::new("fire-extinguisher", elsewhere, b, "foam"))?;
    let foam = other.id().ok_or("admitted")?;
    show(
        "citing a tile from another room",
        &store.admit(Candidate::new("fire-extinguisher", root, b, "powder").falsifies([foam]))?,
    );

    show(
        "citing a tile that does not exist",
        &store.admit(
            Candidate::new("fire-extinguisher", root, b, "powder")
                .falsifies([servo_mind::TileId::from_raw(99)]),
        )?,
    );

    show(
        "an empty job name",
        &store.admit(Candidate::new("", root, b, "powder"))?,
    );

    let powder =
        store.admit(Candidate::new("fire-extinguisher", root, b, "powder").falsifies([water]))?;
    show("new claim that disproves water", &powder);

    // A tile the sweep removed can come back with a fresh record.
    for _ in 0..6 {
        store.record_outcome(powder.id().ok_or("admitted")?, false)?;
    }
    store.sweep();
    show(
        "re-adding the discredited powder",
        &store.admit(Candidate::new("fire-extinguisher", root, b, "powder"))?,
    );

    show(
        "citing water again (already superseded)",
        &store.admit(Candidate::new("fire-extinguisher", root, a, "halon").falsifies([water]))?,
    );
    Ok(())
}
