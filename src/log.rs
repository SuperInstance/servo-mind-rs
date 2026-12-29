//! The versioned log envelope.
//!
//! A store is its event log, and the log is the thing that ends up on disk,
//! on the wire, or in a backup. Without a version on it, nothing can tell a
//! log written by this crate from one written by a future crate whose events
//! happen to share the JSON keys. This module is the envelope that carries
//! that answer.
//!
//! [`LogFile`] pairs the events with the format version that wrote them.
//! [`LogFile::replay`] accepts only a version this build understands, so a
//! log from an incompatible future build fails with a clear error instead of
//! a cascade of "unknown variant" from the deserializer, or worse, a silent
//! misread.
//!
//! The crate does no I/O itself; this module only defines the envelope.
//! Serialization is the caller's job, the same way durability is. With the
//! `serde` feature, `LogFile` implements `Serialize` and `Deserialize` like
//! everything else the crate stores.

use alloc::vec::Vec;

use crate::error::{Error, Result};
use crate::store::{Event, Store};

/// The version of the log format this build reads and writes.
///
/// Bumped whenever the meaning of a field on any [`Event`] changes in a way
/// that an older reader would misinterpret. Additive changes that old
/// readers survive do not require a bump.
pub const LOG_FORMAT_VERSION: u32 = 1;

/// A store's event log, wrapped in the format version that wrote it.
///
/// Construct one with [`LogFile::from_store`], serialize it however the
/// caller likes, and rebuild the store with [`LogFile::replay`]. The
/// envelope adds one field over the raw event list, so a log that already
/// exists as a bare `Vec<Event<_>>` can be upgraded by hand.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LogFile<P> {
    /// The version of the format the writer used. Readers must reject a
    /// version they do not understand rather than guess.
    pub format_version: u32,
    /// The events, in the order the store applied them.
    pub events: Vec<Event<P>>,
}

impl<P: Clone + PartialEq> LogFile<P> {
    /// Wraps a store's current log in the envelope, stamped with this
    /// build's [`LOG_FORMAT_VERSION`].
    #[must_use]
    pub fn from_store(store: &Store<P>) -> Self {
        Self {
            format_version: LOG_FORMAT_VERSION,
            events: store.events().to_vec(),
        }
    }

    /// Rebuilds the store, rejecting a log written by another format version.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Replay`] with the reason
    /// `"unsupported log format version"` at index 0 when
    /// `format_version` is not [`LOG_FORMAT_VERSION`], and the usual replay
    /// errors otherwise. A truncated or corrupt serialization is the
    /// caller's deserialization error, which is an `Err`, never a panic.
    pub fn replay(self) -> Result<Store<P>> {
        if self.format_version != LOG_FORMAT_VERSION {
            return Err(Error::Replay {
                at: 0,
                reason: "unsupported log format version",
            });
        }
        Store::replay(&self.events)
    }
}
