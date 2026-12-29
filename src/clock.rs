//! Logical time: the **T** dimension of the theory.
//!
//! A servo-mind store never reads a wall clock. Every mutation advances a
//! logical [`Tick`] by one, so a store's state is a pure function of the events
//! that produced it. That is what makes [`Store::replay`](crate::Store::replay)
//! exact and what lets two agents that never share a clock still agree on what
//! happened before what.
//!
//! For fleets that exchange events, [`Stamp`] is a Lamport timestamp: it pairs
//! the tick with the origin that produced it, so stamps from different stores
//! can be ordered consistently.

use core::cmp::Ordering;

use crate::ids::AgentId;

/// A position on a store's logical clock.
///
/// Ticks count mutations, not seconds. How much a tick means is up to the
/// application: one probe, one request, one batch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Tick(u64);

impl Tick {
    /// The tick every new store starts at.
    pub const ZERO: Self = Self(0);

    /// Builds a tick from its numeric value.
    #[must_use]
    pub const fn from_raw(value: u64) -> Self {
        Self(value)
    }

    /// The numeric value of this tick.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }

    /// Returns the tick that follows this one.
    ///
    /// The clock saturates rather than wrapping, so it never reorders history.
    #[must_use]
    pub const fn next(self) -> Self {
        match self.0.checked_add(1) {
            Some(value) => Self(value),
            None => self,
        }
    }

    /// How many ticks separate an earlier tick from this one.
    #[must_use]
    pub const fn saturating_duration_since(self, earlier: Self) -> u64 {
        self.0.saturating_sub(earlier.0)
    }
}

/// A Lamport timestamp: a logical tick together with the agent that produced it.
///
/// Two stamps are ordered by tick, then by origin, which gives every event a
/// total order that every participant computes identically.
///
/// # Example
///
/// ```
/// use servo_mind::{AgentId, Stamp, Tick};
///
/// let mut here = Stamp::new(Tick::ZERO, AgentId::from_raw(1));
/// let there = Stamp::new(Tick::ZERO, AgentId::from_raw(2));
///
/// // Both sides tick independently...
/// let here_later = here.next();
/// let there_later = there.next();
/// assert_eq!(here_later.cmp(&there_later), core::cmp::Ordering::Less); // same tick, lower origin
///
/// // ...and observing a remote stamp always moves a local clock past it.
/// here.observe(&there_later);
/// assert!(here > there_later);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Stamp {
    tick: Tick,
    origin: AgentId,
}

impl Stamp {
    /// Builds a stamp for `origin` at `tick`.
    #[must_use]
    pub const fn new(tick: Tick, origin: AgentId) -> Self {
        Self { tick, origin }
    }

    /// The tick part of the stamp.
    #[must_use]
    pub const fn tick(&self) -> Tick {
        self.tick
    }

    /// The agent that produced the stamp.
    #[must_use]
    pub const fn origin(&self) -> AgentId {
        self.origin
    }

    /// Returns the next local tick, keeping the origin.
    #[must_use]
    pub fn next(&self) -> Self {
        Self {
            tick: self.tick.next(),
            origin: self.origin,
        }
    }

    /// Advances this stamp past a remote one.
    ///
    /// After the call, `self` is strictly greater than `remote`. This is the
    /// Lamport rule: a clock that hears about a later tick jumps past it.
    pub fn observe(&mut self, remote: &Self) {
        if remote.tick >= self.tick {
            self.tick = remote.tick.next();
        }
    }
}

impl PartialOrd for Stamp {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Stamp {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.tick, self.origin).cmp(&(other.tick, other.origin))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happens_before_implies_ordered() {
        let a = AgentId::from_raw(7);
        let mut x = Stamp::new(Tick::ZERO, a);
        let y = x.next().next();
        assert!(x < y);
        x.observe(&y);
        assert!(x > y);
    }

    #[test]
    fn tick_saturates_instead_of_wrapping() {
        let max = Tick::from_raw(u64::MAX);
        assert_eq!(max.next(), max);
    }

    #[test]
    fn observing_an_older_stamp_changes_nothing() {
        let a = AgentId::from_raw(1);
        let mut x = Stamp::new(Tick::from_raw(5), a);
        let old = Stamp::new(Tick::from_raw(2), AgentId::from_raw(9));
        x.observe(&old);
        assert_eq!(x.tick().get(), 5);
    }
}
