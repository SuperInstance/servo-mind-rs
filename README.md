# servo-mind

[![CI](https://github.com/SuperInstance/servo-mind-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/SuperInstance/servo-mind-rs/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/servo-mind.svg)](https://crates.io/crates/servo-mind)
[![Docs](https://docs.rs/servo-mind/badge.svg)](https://docs.rs/servo-mind)
[![MSRV](https://img.shields.io/badge/rust-1.88%2B-blue.svg)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/SuperInstance/servo-mind-rs/blob/main/LICENSE)

A self-tuning belief store for agents. Every claim carries a track record,
a new claim must disprove or extend what the store already holds, evidence
fades when it stops being refreshed, and the store's own thresholds adapt
to how often it is wrong.

`servo-mind` is a clean, dependency-free implementation of
[servo-mind-theory](https://github.com/SuperInstance/servo-mind-theory):
a Rust crate rather than a pile of essays, with every metaphor turned into
one mechanism and one test.

## Why

An agent that keeps a knowledge base has three problems this crate solves
together:

- **Bloat.** Agents restate what is already known. The *gate* refuses a claim
  that repeats an active one and tells you which tile it repeats.
- **Staleness.** What worked last month may not work today. Evidence *decays*
  unless refreshed, and the *sweep* removes tiles that have been forgotten or
  shown not to work.
- **Fixed thresholds.** A forget-rate tuned for one workload is wrong for the
  next. The *servo* moves the thresholds between epochs, from the outcomes
  the store itself recorded.

## Quick start

```toml
[dependencies]
servo-mind = "0.2"
```

```rust
use servo_mind::{Candidate, Params, Path, Rejection, Store};

let mut store = Store::new(Params::default())?;
let kitchen = store.scope("kitchen", store.root_scope())?;
let scout = store.agent("scout");

// The first tiles for a job are admitted without a disproof.
let water = store
    .admit(Candidate::new("fire-extinguisher", kitchen, scout, "water"))?
    .id()
    .ok_or("admitted")?;

// Use it, and tell the store what happened.
store.record_outcome(water, true)?;
store.record_outcome(water, false)?;

// Repeating an active claim is turned away, and the original is named.
let repeat = store.admit(Candidate::new("fire-extinguisher", kitchen, scout, "water"))?;
assert!(matches!(repeat.rejection(), Some(Rejection::Restatement { .. })));

// A new claim for the same job must say which tile it disproves.
let powder = Candidate::new("fire-extinguisher", kitchen, scout, "powder").falsifies([water]);
assert!(matches!(store.admit(powder)?.path(), Some(Path::Falsifies(_))));

// Ask for the job and get whichever tile fills it best right now.
let best = store.best("fire-extinguisher", kitchen).ok_or("someone fills the job")?;
assert_eq!(*best.payload(), "powder");
# Ok::<(), Box<dyn std::error::Error>>(())
```

## The five things a store does

| Operation | Theory name | What it means |
|---|---|---|
| [`admit`](https://docs.rs/servo-mind/latest/servo_mind/struct.Store.html#method.admit) | disproof-only gate | a claim becomes a tile if it is new, fills a vacancy, disproves an active tile, or rediscovers a swept one |
| [`record_outcome`](https://docs.rs/servo-mind/latest/servo_mind/struct.Store.html#method.record_outcome) | encoder tick | the tile was used, and it worked or it did not |
| [`sweep`](https://docs.rs/servo-mind/latest/servo_mind/struct.Store.html#method.sweep) | mortality sweep | tiles whose evidence evaporated, or that were shown not to work, are removed |
| [`fold`](https://docs.rs/servo-mind/latest/servo_mind/struct.Store.html#method.fold) / [`unfold`](https://docs.rs/servo-mind/latest/servo_mind/struct.Store.html#method.unfold) | room ↔ tile | a whole room collapses into one handle, and back |
| [`Servo::cycle`](https://docs.rs/servo-mind/latest/servo_mind/struct.Servo.html#method.cycle) | feedback processor | read recent outcomes, adjust the store's parameters, sweep |

Two more pieces sit beside the store: a [`Prober`](https://docs.rs/servo-mind/latest/servo_mind/struct.Prober.html)
that finds where knowledge is weak and picks what to test next, and a
[`Convergence`](https://docs.rs/servo-mind/latest/servo_mind/struct.Convergence.html)
tracker that tells independent agreement apart from copying.

## Guarantees

- **No panics on any input.** Every fallible operation returns a `Result`,
  rejections are values rather than errors, and the crate contains no
  `unsafe` code. This is checked by property tests that throw random
  operations and random identifiers at the store.
- **Determinism.** A store is a pure function of its event log. There is no
  wall clock and no random hashing, so `Store::replay` rebuilds a store
  bit for bit and two stores given the same events agree exactly.
- **A consistent gate.** The gate's verdict depends only on the store's
  state and the candidate. The servo changes the rules only at epoch
  boundaries, and only by a bounded step.
- **`no_std`.** The crate needs `alloc` and nothing else. The only optional
  dependency is `serde`, behind the feature of the same name.

## How the theory maps onto the code

| Theory | Mechanism | Checked by |
|---|---|---|
| the encoder measures the gap between intent and outcome | `record_outcome` and [`Gap`](https://docs.rs/servo-mind/latest/servo_mind/struct.Gap.html) | `tests/servo.rs`, `sim_feedback` |
| tiles carry a win/loss record | [`Tile`](https://docs.rs/servo-mind/latest/servo_mind/struct.Tile.html) with a [`Beta`](https://docs.rs/servo-mind/latest/servo_mind/struct.Beta.html) record | `tests/fold.rs`, `tests/properties.rs` |
| the mortality sweep and pheromone evaporation | [`sweep`](https://docs.rs/servo-mind/latest/servo_mind/sweep/index.html) with `retention` | `tests/sweep.rs`, `sim_evaporation` |
| the disproof-only gate | [`gate`](https://docs.rs/servo-mind/latest/servo_mind/gate/index.html) | `tests/gate.rs`, `tests/properties.rs` |
| Lamport clocks, the T dimension | [`Tick`](https://docs.rs/servo-mind/latest/servo_mind/struct.Tick.html), [`Stamp`](https://docs.rs/servo-mind/latest/servo_mind/struct.Stamp.html) | `tests/replay.rs` |
| room ↔ tile folding, the S dimension | `fold` and `unfold` | `tests/fold.rs` |
| job names rather than composition names | `candidates` and `best` look up by job | `tests/fold.rs` |
| active sonar and the desire loop | [`probe`](https://docs.rs/servo-mind/latest/servo_mind/probe/index.html) | `tests/probe.rs`, `sim_explorer_ratio` |
| the feedback processor and the cowboy's consistency | [`servo`](https://docs.rs/servo-mind/latest/servo_mind/servo/index.html) | `tests/servo.rs`, `tests/properties.rs` |
| convergence, not voting | [`fleet`](https://docs.rs/servo-mind/latest/servo_mind/fleet/index.html) | `tests/fleet.rs`, `sim_convergence` |

The full mapping, with the design decision behind each row, is in
[`docs/THEORY_MAP.md`](https://github.com/SuperInstance/servo-mind-rs/blob/main/docs/THEORY_MAP.md) and the [`docs/adr/`](https://github.com/SuperInstance/servo-mind-rs/tree/main/docs/adr) directory.

## Evidence, not assertion

The theory makes claims. The crate ships deterministic simulations that test
the ones a single library can test, and reports the results whether or not
they support the theory. Run them yourself:

```sh
cargo run --release --example sim_feedback
cargo run --release --example sim_evaporation
cargo run --release --example sim_convergence
cargo run --release --example sim_explorer_ratio
```

The short version: a store that never records outcomes never corrects
itself when the world changes; the sweep is what makes correction fast; a
majority vote is won by copies while convergence is not; and a small amount
of random exploration beat none at all in every world tried. The proposed
1% evaporation rate was *not* special. Numbers and caveats are in
[`docs/RESULTS.md`](https://github.com/SuperInstance/servo-mind-rs/blob/main/docs/RESULTS.md).

## Learn it

* **[The tutorial](https://github.com/SuperInstance/servo-mind-rs/tree/main/book)** (`book/`) takes you
  from an empty store to a router, a recipe store, and a fleet in eight short
  chapters. Every code block in it is compiled and run as part of the test
  suite.
* **[The examples](https://github.com/SuperInstance/servo-mind-rs/tree/main/examples)** are complete,
  commented programs: a model router that re-routes when a provider degrades
  (`router`), a coding agent's recipe store (`recipes`), three agents sharing
  tiles (`fleet_exchange`), and saving, loading, and compacting a store
  (`persistence`).
* **[The templates](https://github.com/SuperInstance/servo-mind-rs/tree/main/templates)** are two
  crates to copy and rename: `router-agent` and `knowledge-cli`. Each has a
  test and a README.
* **[The design notes](https://github.com/SuperInstance/servo-mind-rs/blob/main/docs/DESIGN.md)**
  explain every decision, and **[the results](https://github.com/SuperInstance/servo-mind-rs/blob/main/docs/RESULTS.md)**
  report what the crate's simulations found about the theory, including where
  its own mechanisms underperform.

## Features

| Feature | Default | Adds |
|---|---|---|
| `serde` | off | `Serialize` and `Deserialize` for every public type, including the event log |

## Minimum supported Rust version

Rust 1.88. The MSRV is tested in CI and only changes in a minor release.

## Status

This is a `0.x` release: the API may change between minor versions. See
[`CHANGELOG.md`](https://github.com/SuperInstance/servo-mind-rs/blob/main/CHANGELOG.md) for what changed and
[`CONTRIBUTING.md`](https://github.com/SuperInstance/servo-mind-rs/blob/main/CONTRIBUTING.md) for how to help. Security reports are
handled as described in [`SECURITY.md`](https://github.com/SuperInstance/servo-mind-rs/blob/main/SECURITY.md).

## Related work

`servo-mind` is part of the Cocapn Fleet and is the Rust counterpart of the
Python [`servo-mind`](https://github.com/SuperInstance/servo-mind) research
prototype; [`docs/PORTING.md`](https://github.com/SuperInstance/servo-mind-rs/blob/main/docs/PORTING.md) lists how the two correspond.
It is independent of, and intended to compose with, the fleet's other
crates: payloads are generic, so a tile can hold whatever another crate
produces.

The gate's supersede-and-retract lifecycle is a small belief-revision
system in the tradition of the AGM model and truth maintenance; the evidence
model is Bayesian counting with a Wilson score interval; the prober is a
seeded, deterministic bandit.

## License

MIT. See [LICENSE](https://github.com/SuperInstance/servo-mind-rs/blob/main/LICENSE).
