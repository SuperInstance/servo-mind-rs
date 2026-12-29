#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]
#![doc = include_str!("doc/overview.md")]
//! # Module map
//!
//! | Module | Theory name | What lives there |
//! |---|---|---|
//! | [`store`] | PLATO tile store, event log | [`Store`], [`Params`], [`Event`] |
//! | [`gate`] | disproof-only gate | [`Admission`], [`Path`], [`Rejection`], [`preview`](Store::preview) |
//! | [`tile`] | tile lifecycle | [`Tile`], [`Candidate`], [`Status`], [`Cause`], [`TileKind`] |
//! | [`stats`] | win/loss record | [`Beta`], [`Interval`], [`Confidence`] |
//! | [`sweep`] | mortality sweep | [`SweepReport`] |
//! | [`servo`] | encoder feedback processor | [`Servo`], [`FeedbackProcessor`], [`Gap`], [`Snapshot`], [`Adjustment`] |
//! | [`probe`] | active sonar, desire loop | [`Prober`], [`Desire`], [`Hunger`], [`BlindSpot`], [`ProbeTarget`] |
//! | [`fleet`] | fleet convergence | [`Convergence`], [`ConvergenceReport`], [`Lineage`], [`Subject`] |
//! | [`exchange`] | I2I tile protocol | [`TileBundle`], [`ImportOutcome`], [`export`](Store::export), [`import`](Store::import) |
//! | [`clock`] | T dimension | [`Tick`], [`Stamp`] |
//! | [`ids`] | addressing | [`TileId`], [`ScopeId`], [`AgentId`] |
//! | [`log`] | the versioned event-log envelope | [`LogFile`], [`LOG_FORMAT_VERSION`] |
//! | [`rng`] | bootstrap variation | [`Rng`] |
//! | [`error`] | | [`Error`], [`Result`] |
//!
//! # Guarantees
//!
//! * **No panics on any input.** Every fallible operation returns a
//!   [`Result`]. The one exception is documented on
//!   [`Store::advance`](crate::Store::advance), which panics on more than
//!   [`MAX_ADVANCE_TICKS`] ticks rather than loop
//!   forever; [`Store::try_advance`](crate::Store::try_advance) is the
//!   fallible form. The crate contains no `unsafe` code and forbids it.
//! * **Determinism.** A store's state is a pure function of its event log.
//!   Iteration order is defined by identifiers, never by hashing, so the same
//!   log produces the same store on every platform.
//! * **Consistent gate.** Within a store state, the gate's verdict on a
//!   candidate depends only on the candidate and the state. The
//!   [`Servo`] changes the rules only at epoch boundaries.
//! * **`no_std`.** The crate needs `alloc` and nothing else. The only optional
//!   dependency is `serde`, behind the feature of the same name.
//!
//! # Status
//!
//! This is a `0.2` release. The API may change between minor versions; see the
//! changelog for what did. The crate's simulations (`examples/` starting with
//! `sim_`) are the evidence base for the theory's claims and are reported
//! honestly, including where the claims do not hold.

#[cfg(test)]
use {criterion as _, proptest as _, serde_json as _};
extern crate alloc;

pub mod clock;
pub mod error;
pub mod exchange;
pub mod fleet;
pub mod gate;
pub mod ids;
pub mod log;
pub mod probe;
pub mod rng;
pub mod servo;
pub mod stats;
pub mod store;
pub mod sweep;
pub mod tile;

pub use crate::clock::{Stamp, Tick};
pub use crate::error::{Error, Result};
pub use crate::exchange::{ImportOutcome, TileBundle};
pub use crate::fleet::{Convergence, ConvergenceReport};
pub use crate::gate::{Admission, Path, Rejection};
pub use crate::ids::{AgentId, Lineage, ScopeId, Subject, TileId};
pub use crate::log::{LOG_FORMAT_VERSION, LogFile};
pub use crate::probe::{BlindSpot, Desire, Hunger, Probe, ProbeTarget, Prober};
pub use crate::rng::Rng;
pub use crate::servo::{
    Adjustment, CycleReport, FeedbackProcessor, Gap, Param, Reason, Servo, Snapshot,
};
pub use crate::stats::{Beta, Confidence, Interval};
pub use crate::store::{
    Checkpoint, Event, MAX_ADVANCE_TICKS, Outcome, Params, ScopeRecord, Store, Summary,
};
pub use crate::sweep::SweepReport;
pub use crate::tile::{Candidate, Cause, Status, Tile, TileKind};

/// Compiles the README's Rust examples as doctests so they cannot drift.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

/// Compiles the design-notes examples as doctests.
#[cfg(doctest)]
#[doc = include_str!("../docs/DESIGN.md")]
struct DesignDocDoctests;

/// The tutorial, so every code block in it compiles and runs.
#[cfg(doctest)]
#[doc = include_str!("../book/src/chapter_1.md")]
struct BookChapter1;

/// The tutorial, so every code block in it compiles and runs.
#[cfg(doctest)]
#[doc = include_str!("../book/src/chapter_2.md")]
struct BookChapter2;

/// The tutorial, so every code block in it compiles and runs.
#[cfg(doctest)]
#[doc = include_str!("../book/src/chapter_3.md")]
struct BookChapter3;

/// The tutorial, so every code block in it compiles and runs.
#[cfg(doctest)]
#[doc = include_str!("../book/src/chapter_4.md")]
struct BookChapter4;

/// The tutorial, so every code block in it compiles and runs.
#[cfg(all(doctest, feature = "serde"))]
#[doc = include_str!("../book/src/chapter_5.md")]
struct BookChapter5;

/// The tutorial, so every code block in it compiles and runs.
#[cfg(doctest)]
#[doc = include_str!("../book/src/chapter_6.md")]
struct BookChapter6;

/// The tutorial, so every code block in it compiles and runs.
#[cfg(doctest)]
#[doc = include_str!("../book/src/chapter_7.md")]
struct BookChapter7;

/// The tutorial, so every code block in it compiles and runs.
#[cfg(doctest)]
#[doc = include_str!("../book/src/chapter_8.md")]
struct BookChapter8;
