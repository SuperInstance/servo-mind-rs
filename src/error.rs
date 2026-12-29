//! The error type returned by every fallible operation.

use core::fmt;

use crate::ids::{AgentId, ScopeId, TileId};

/// Everything that can go wrong when using a store.
///
/// There are two kinds of failure, and the crate keeps them apart:
///
/// * **A rejected claim is not an error.** When the gate refuses a candidate,
///   [`Store::admit`](crate::Store::admit) returns an
///   [`Admission::Rejected`](crate::Admission::Rejected) in the `Ok` arm.
///   Rejection is the gate doing its job.
/// * **An unknown identifier is an error.** It means the caller passed a handle
///   from a different store, or one that was never issued. The `Error` variants
///   below cover that case and malformed parameters or event logs.
///
/// No public function panics on any input, with one documented exception:
/// [`Store::advance`](crate::Store::advance) panics above `MAX_ADVANCE_TICKS`;
/// [`try_advance`](crate::Store::try_advance) is the fallible form.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Error {
    /// A tile identifier this store never issued.
    UnknownTile {
        /// The identifier that was not recognised.
        id: TileId,
    },
    /// A scope identifier this store never issued.
    UnknownScope {
        /// The identifier that was not recognised.
        id: ScopeId,
    },
    /// An agent identifier this store never issued.
    UnknownAgent {
        /// The identifier that was not recognised.
        id: AgentId,
    },
    /// The tile exists but can no longer be acted on (it is already superseded,
    /// retracted, or dead).
    NotActive {
        /// The identifier of the tile.
        id: TileId,
    },
    /// The tile is not a folded scope and cannot be unfolded.
    NotAFoldedScope {
        /// The identifier of the tile.
        id: TileId,
    },
    /// The root scope has no parent, so there is nowhere to put a tile that
    /// stands for it.
    CannotFoldRoot,
    /// A parameter was outside its allowed range.
    InvalidParams {
        /// Which parameter, for example `"retention"`.
        param: &'static str,
        /// The rejected value.
        value: f64,
    },
    /// An event log could not be replayed, for example because it was edited.
    Replay {
        /// The index of the event that failed.
        at: usize,
        /// A short machine-readable description of what was wrong.
        reason: &'static str,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTile { id } => write!(f, "unknown tile {id}"),
            Self::UnknownScope { id } => write!(f, "unknown scope {id}"),
            Self::UnknownAgent { id } => write!(f, "unknown agent {id}"),
            Self::NotActive { id } => write!(f, "tile {id} is no longer active"),
            Self::NotAFoldedScope { id } => write!(f, "tile {id} is not a folded scope"),
            Self::CannotFoldRoot => f.write_str("the root scope cannot be folded"),
            Self::InvalidParams { param, value } => {
                write!(f, "parameter `{param}` is out of range: {value}")
            }
            Self::Replay { at, reason } => write!(f, "cannot replay event {at}: {reason}"),
        }
    }
}

impl core::error::Error for Error {}

/// The result type used throughout the crate.
pub type Result<T> = core::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    #[test]
    fn messages_name_the_identifier() {
        let error = Error::UnknownTile {
            id: TileId::from_raw(3),
        };
        assert_eq!(format!("{error}"), "unknown tile TileId(3)");
        let error = Error::Replay {
            at: 7,
            reason: "tile referenced before admission",
        };
        assert_eq!(
            format!("{error}"),
            "cannot replay event 7: tile referenced before admission"
        );
    }
}
