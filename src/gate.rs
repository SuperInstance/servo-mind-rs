//! The gate: what it takes for a candidate to become a tile.
//!
//! The theory's name for this is the *disproof-only gate*. Its rule is that a
//! new claim is only interesting if it **disproves or extends** what the store
//! already holds. A claim that merely repeats an active tile is turned away;
//! the caller is told which tile it repeats, so the repetition can be recorded
//! as evidence for the original instead.
//!
//! The gate has three ways to admit a candidate, returned as a [`Path`]:
//!
//! 1. [`Path::Seed`] — during a job's seed phase (its first `n` tiles,
//!    see [`Params::seed_phase`](crate::Params::seed_phase)) the disproof rule
//!    is waived, so a new store has something on its shelves.
//! 2. [`Path::Vacancy`] — no active tile fills this job in this scope yet.
//! 3. [`Path::Falsifies`] — the candidate names the active tiles it disproves.
//!    They are superseded; it takes their place.
//! 4. [`Path::Rediscovered`] — the candidate carries the same content as a tile
//!    the sweep removed earlier. Knowledge that was forgotten, or that stopped
//!    working in a world that has since changed, is allowed back in with a
//!    fresh record. The tombstone it matches stays in the history.
//!
//! Everything else is a [`Rejection`], which is a normal outcome rather than an
//! error.
//!
//! # The gate is a pure function
//!
//! [`Store::preview`](crate::Store::preview) runs the gate without changing
//! anything. Given the same store state and the same candidate, it always
//! returns the same verdict; the crate property-tests this. That matters
//! because an agent learning from the gate needs the gate to be consistent:
//! a claim accepted today for reason X must not be rejected tomorrow for the
//! same reason.
//!
//! ```
//! use servo_mind::{Admission, Candidate, Params, Rejection, Store};
//!
//! let mut store = Store::new(Params { seed_phase: 0, ..Params::default() })?;
//! let root = store.root_scope();
//! let a = store.agent("a");
//!
//! // First claim for the job: a vacancy.
//! let first = store.admit(Candidate::new("fire-extinguisher", root, a, "water"))?;
//! assert!(matches!(first, Admission::Admitted { path: _, .. }));
//!
//! // Same job, same content: a restatement.
//! let repeat = store.admit(Candidate::new("fire-extinguisher", root, a, "water"))?;
//! assert!(matches!(repeat, Admission::Rejected(Rejection::Restatement { .. })));
//!
//! // Same job, new content, but no disproof cited.
//! let unsupported = store.admit(Candidate::new("fire-extinguisher", root, a, "powder"))?;
//! assert_eq!(unsupported.rejection(), Some(&Rejection::NoDisproof));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use alloc::vec::Vec;
use core::fmt;

use crate::ids::TileId;

/// The reason a candidate was admitted.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Path {
    /// Admitted because the job is still in its seed phase.
    Seed,
    /// Admitted because nothing else was filling this job in this scope.
    Vacancy,
    /// Admitted because it disproves the listed tiles, which are now superseded.
    Falsifies(Vec<TileId>),
    /// Admitted because it repeats a tile the sweep removed, which is not
    /// replaced: the new tile starts with a fresh record.
    Rediscovered {
        /// The swept tile it matches.
        predecessor: TileId,
    },
}

/// The reason a candidate was turned away.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Rejection {
    /// The job name is empty. A tile must say what it is for.
    EmptyJob,
    /// An active tile in the same scope already carries exactly this content.
    Restatement {
        /// The tile that already says this. Record an outcome for it instead.
        existing: TileId,
    },
    /// The job is already filled and the candidate does not say which tiles it
    /// disproves.
    NoDisproof,
    /// A cited tile exists but is not active: it was already superseded,
    /// retracted, or swept. Cite whatever is active now.
    StaleCitation {
        /// The cited tile.
        cited: TileId,
    },
    /// A cited tile does not exist in this store.
    UnknownCitation {
        /// The cited tile.
        cited: TileId,
    },
    /// A cited tile is active but fills a different job or scope. A tile can
    /// only disprove a competitor for the same role in the same room.
    ForeignCitation {
        /// The cited tile.
        cited: TileId,
    },
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Seed => f.write_str("seed phase"),
            Self::Vacancy => f.write_str("vacancy"),
            Self::Falsifies(cited) => write!(f, "disproves {cited:?}"),
            Self::Rediscovered { predecessor } => write!(f, "rediscovered, formerly {predecessor}"),
        }
    }
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyJob => f.write_str("the job name is empty"),
            Self::Restatement { existing } => write!(f, "restates active tile {existing}"),
            Self::NoDisproof => f.write_str("the job is filled and no disproof is cited"),
            Self::StaleCitation { cited } => write!(f, "cited tile {cited} is no longer active"),
            Self::UnknownCitation { cited } => write!(f, "cited tile {cited} does not exist"),
            Self::ForeignCitation { cited } => {
                write!(f, "cited tile {cited} fills a different job or scope")
            }
        }
    }
}

impl fmt::Display for Admission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Admitted { id, path } => write!(f, "admitted {id} by {path}"),
            Self::Rejected(reason) => write!(f, "rejected: {reason}"),
        }
    }
}

impl Rejection {
    /// A short, stable identifier, handy for metrics and logs.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::EmptyJob => "empty_job",
            Self::Restatement { .. } => "restatement",
            Self::NoDisproof => "no_disproof",
            Self::StaleCitation { .. } => "stale_citation",
            Self::UnknownCitation { .. } => "unknown_citation",
            Self::ForeignCitation { .. } => "foreign_citation",
        }
    }
}

/// The gate's verdict on one candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Admission {
    /// The candidate became a tile.
    Admitted {
        /// The new tile.
        id: TileId,
        /// Why it was admitted.
        path: Path,
    },
    /// The candidate was turned away.
    Rejected(Rejection),
}

impl Admission {
    /// The new tile's identifier, or `None` if the candidate was rejected.
    #[must_use]
    pub const fn id(&self) -> Option<TileId> {
        match self {
            Self::Admitted { id, .. } => Some(*id),
            Self::Rejected(_) => None,
        }
    }

    /// Why the candidate was admitted, or `None` if it was rejected.
    #[must_use]
    pub const fn path(&self) -> Option<&Path> {
        match self {
            Self::Admitted { path, .. } => Some(path),
            Self::Rejected(_) => None,
        }
    }

    /// Why the candidate was rejected, or `None` if it was admitted.
    #[must_use]
    pub const fn rejection(&self) -> Option<&Rejection> {
        match self {
            Self::Admitted { .. } => None,
            Self::Rejected(reason) => Some(reason),
        }
    }

    /// Whether the candidate was admitted.
    #[must_use]
    pub const fn is_admitted(&self) -> bool {
        matches!(self, Self::Admitted { .. })
    }

    /// Whether the candidate was rejected.
    #[must_use]
    pub const fn is_rejected(&self) -> bool {
        matches!(self, Self::Rejected(_))
    }
}
