//! Finding blind spots and probing the hungriest one.
//!
//! Run with `cargo run --example probing`.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{Candidate, Desire, Hunger, Params, Prober, Store};
use {criterion as _, proptest as _, serde_json as _};

/// A desire that only cares about rooms nobody has written in.
struct CuriousAboutEmptyRooms;

impl<P> Desire<P> for CuriousAboutEmptyRooms {
    fn hunger(&self, spot: &servo_mind::BlindSpot, _store: &Store<P>) -> f64 {
        if matches!(spot.target, servo_mind::ProbeTarget::Coverage(_)) {
            1.0
        } else {
            0.0
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut store = Store::new(Params {
        seed_phase: 8,
        explore_rate: 0.0,
        ..Params::default()
    })?;
    let root = store.root_scope();
    let scout = store.agent("scout");

    // Two tiles compete for one job; one room is empty.
    store.admit(Candidate::new("fire-extinguisher", root, scout, "water"))?;
    store.admit(Candidate::new("fire-extinguisher", root, scout, "powder"))?;
    store.scope("basement", root)?;

    println!("blind spots:");
    for spot in store.blind_spots() {
        println!(
            "  {:<48} uncertainty {:.2}",
            format!("{:?}", spot.target),
            spot.uncertainty
        );
    }

    let mut prober = Prober::seed(1);
    let hunger = Hunger::default();
    let probe = prober.next(&store, &hunger).ok_or("blind spots exist")?;
    println!(
        "\nwith the default hunger the next probe is {:?} (score {:.2})",
        probe.target, probe.score
    );

    let probe = prober
        .next(&store, &CuriousAboutEmptyRooms)
        .ok_or("blind spots exist")?;
    println!("with a custom desire it is {:?}", probe.target);

    // Probing an untried tile means using it and recording what happened.
    for _ in 0..40 {
        store.record_outcome(probe_target_tile(&store), true)?;
    }
    println!("\nafter forty uses of the first tile, its blind spot is:");
    let tile = probe_target_tile(&store);
    for spot in store.blind_spots() {
        if spot.target == (servo_mind::ProbeTarget::Boundary(tile)) {
            println!(
                "  {:<48} uncertainty {:.2}",
                format!("{:?}", spot.target),
                spot.uncertainty
            );
        }
    }
    Ok(())
}

fn probe_target_tile(store: &Store<&'static str>) -> servo_mind::TileId {
    store
        .best("fire-extinguisher", store.root_scope())
        .map(servo_mind::Tile::id)
        .expect("a tile")
}
