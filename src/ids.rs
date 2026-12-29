//! Opaque identifiers for the things a [`Store`](crate::Store) keeps track of.
//!
//! Every identifier is a small `Copy` handle that is only meaningful for the
//! store that issued it. Passing an identifier from one store to another is
//! not a memory-safety problem, but the receiving store will treat it as
//! unknown and return [`Error::UnknownTile`](crate::Error::UnknownTile) (or
//! the scope/agent equivalent) rather than guessing.
//!
//! Identifiers are assigned in insertion order, start at zero, and are never
//! reused, so they sort chronologically and remain stable across a
//! [`replay`](crate::Store::replay).

use core::fmt;
use core::hash::Hasher as _;

macro_rules! define_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        pub struct $name(u64);

        impl $name {
            /// The numeric value of this identifier.
            ///
            /// This exists for logging and serialization glue. Do not use it to
            /// construct identifiers by hand: the store never validates numbers it
            /// did not issue.
            #[must_use]
            pub const fn get(self) -> u64 {
                self.0
            }

            /// Builds an identifier from a number that the caller promises was
            /// issued by a store with the same identifier space (for example
            /// after deserializing an event log).
            ///
            /// Prefer [`Store::replay`](crate::Store::replay), which builds the
            /// identifiers for you.
            #[must_use]
            pub const fn from_raw(value: u64) -> Self {
                Self(value)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "({})"), self.0)
            }
        }

        impl From<$name> for u64 {
            fn from(id: $name) -> Self {
                id.0
            }
        }
    };
}

define_id!(
    /// A handle to one tile in a store.
    TileId
);
define_id!(
    /// A handle to one scope (a room) in a store's scope tree.
    ScopeId
);
define_id!(
    /// A handle to one agent (an origin of tiles and observations).
    AgentId
);

/// A hash or other key identifying *what* a fleet observation is about.
///
/// Two observations with the same subject are claims about the same thing, which
/// is what lets [`Convergence`](crate::Convergence) decide whether independent
/// agents agree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Subject(u64);

impl Subject {
    /// Builds a subject key from any hashable value.
    #[must_use]
    pub fn of(value: impl core::hash::Hash) -> Self {
        let mut hasher = crate::rng::FnvHasher::default();
        value.hash(&mut hasher);
        Self(hasher.finish())
    }
}

/// Identifies the origin chain of an observation.
///
/// Observations that share a lineage are copies of one another, however many
/// agents hold them. See [`Convergence`](crate::Convergence).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Lineage(u64);

impl Lineage {
    /// Starts a fresh lineage. Two calls never return the same lineage unless
    /// given the same seed.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self(crate::rng::split_mix64(seed))
    }

    /// The lineage's numeric value, for hashing and serialization glue.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}
