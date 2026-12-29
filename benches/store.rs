//! Throughput of the store's hot paths.
//!
//! Run with `cargo bench`. Numbers depend on the machine; the point of these
//! benchmarks is to catch regressions and to show that the gate, outcome
//! recording, and the sweep stay linear in the number of tiles.

// Examples and benchmarks show the happy path: a failed expectation is the report.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use std::hint::black_box;
use {proptest as _, serde_json as _};

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use servo_mind::{Candidate, Params, Store};

/// Builds a store with `n` admitted tiles, all distinct jobs in one scope.
fn filled(n: usize, params: Params) -> Store<&'static str> {
    let mut store = Store::new(params).expect("valid params");
    let root = store.root_scope();
    let agent = store.agent("bench");
    for index in 0..n {
        let job = format!("job-{index}");
        let admission = store
            .admit(Candidate::new(job, root, agent, "payload"))
            .expect("valid ids");
        admission.id().expect("distinct jobs are vacancies");
    }
    store
}

fn admit(c: &mut Criterion) {
    let mut group = c.benchmark_group("admit");
    for n in [1_000_usize, 10_000, 100_000] {
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, &n| {
            b.iter(|| {
                let store = filled(n, Params::default());
                black_box(store);
            });
        });
    }
    group.finish();
}

fn record_outcome(c: &mut Criterion) {
    let mut store = filled(10_000, Params::default());
    let ids: Vec<_> = store.active().map(servo_mind::Tile::id).collect();
    c.bench_function("record_outcome", |b| {
        let mut index = 0_usize;
        b.iter(|| {
            let id = ids[index % ids.len()];
            index += 1;
            black_box(store.record_outcome(black_box(id), true)).expect("active tile");
        });
    });
}

fn candidates(c: &mut Criterion) {
    // Ten active tiles for one job: the lookup has to rank them all.
    let mut store = Store::new(Params {
        seed_phase: 0,
        ..Params::default()
    })
    .expect("valid params");
    let root = store.root_scope();
    let agent = store.agent("bench");
    for index in 0..10_u8 {
        let previous: Vec<_> = store
            .candidates("fire-extinguisher", root)
            .iter()
            .copied()
            .map(servo_mind::Tile::id)
            .collect();
        store
            .admit(
                Candidate::new("fire-extinguisher", root, agent, format!("variant-{index}"))
                    .falsifies(previous),
            )
            .expect("valid ids");
    }
    c.bench_function("candidates_ranking", |b| {
        b.iter(|| black_box(store.candidates(black_box("fire-extinguisher"), black_box(root))));
    });
}

fn sweep(c: &mut Criterion) {
    let mut group = c.benchmark_group("sweep");
    for n in [1_000_usize, 10_000, 100_000] {
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, &n| {
            // Use a clone so each iteration sweeps an identical, unswept store.
            let store = filled(n, Params::default());
            b.iter(|| black_box(store.clone().sweep()));
        });
    }
    group.finish();
}

fn replay(c: &mut Criterion) {
    let store = filled(10_000, Params::default());
    let events = store.events().to_vec();
    c.bench_function("replay_10k", |b| {
        b.iter(|| black_box(Store::replay(black_box(&events)).expect("valid log")));
    });
}

criterion_group!(benches, admit, record_outcome, candidates, sweep, replay);
criterion_main!(benches);
