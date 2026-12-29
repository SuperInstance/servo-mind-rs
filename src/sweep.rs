//! The sweep: how a store forgets.
//!
//! The theory calls this the *mortality sweep* and compares it to a pheromone
//! trail that no ant has refreshed. The crate separates the two reasons a tile
//! can be removed, because they are different failures:
//!
//! * **Stale** ([`Cause::Stale`](crate::Cause::Stale)) — the tile's evidence evaporated. Evidence
//!   fades by `retention` per tick (see [`Params::retention`](crate::Params::retention)),
//!   and each outcome deposits one unit, so a tile in regular use keeps a
//!   steady record while a tile nobody uses fades away. Once what is left
//!   falls below [`Params::min_evidence`](crate::Params::min_evidence), the
//!   tile is forgotten. This happens to good tiles and bad ones alike if
//!   nobody uses them.
//! * **Discredited** ([`Cause::Discredited`](crate::Cause::Discredited)) — the tile was tried enough to
//!   conclude that it does not work: even the optimistic end of its credible
//!   interval sits below
//!   [`Params::discredit_upper`](crate::Params::discredit_upper). One failure
//!   never discredits a tile; the interval is too wide to conclude anything.
//!
//! Unlike a quota-based sweep ("delete the bottom 15%"), this one removes
//! nothing when nothing deserves removal, and it never removes a tile that has
//! not been tried just for being unlucky. A newly admitted tile has no
//! evidence, so to give it a chance to be tried every tile starts with one
//! unit of novelty that evaporates like evidence from the moment it is
//! admitted; an untried tile is forgotten after about 69 ticks at the default
//! retention.
//!
//! [`Store::sweep`](crate::Store::sweep) returns a [`SweepReport`] listing what
//! it removed and why. Tiles removed by the sweep become
//! [`Status::Dead`](crate::Status::Dead) tombstones rather than vanishing.
//!
//! ```
//! use servo_mind::{Candidate, Cause, Params, Store};
//!
//! let mut store = Store::new(Params { seed_phase: 0, ..Params::default() })?;
//! let root = store.root_scope();
//! let agent = store.agent("a");
//!
//! // A claim that fails six times in a row is written off...
//! let dud = store.admit(Candidate::new("dud", root, agent, "dud"))?.id().ok_or("vacancy admits")?;
//! for _ in 0..6 {
//!     store.record_outcome(dud, false)?;
//! }
//!
//! // ...while a claim nobody has tried yet is left alone.
//! let untried = store.admit(Candidate::new("untried", root, agent, "untried"))?.id().ok_or("vacancy admits")?;
//!
//! let report = store.sweep();
//! assert_eq!(report.discredited(), &[dud]);
//! assert!(report.removed().all(|id| *id != untried));
//! assert_eq!(store.get(untried).ok_or("missing")?.status(), servo_mind::Status::Active);
//! assert!(matches!(store.get(dud).ok_or("missing")?.status(), servo_mind::Status::Dead { cause: Cause::Discredited }));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use alloc::vec::Vec;
use core::fmt;

use crate::ids::TileId;

/// What one run of the sweep did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SweepReport {
    discredited: Vec<TileId>,
    stale: Vec<TileId>,
}

impl fmt::Display for SweepReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} discredited, {} stale",
            self.discredited.len(),
            self.stale.len()
        )
    }
}

impl SweepReport {
    pub(crate) fn new(discredited: Vec<TileId>, stale: Vec<TileId>) -> Self {
        Self { discredited, stale }
    }

    /// Tiles removed because they were shown not to work, in identifier order.
    #[must_use]
    pub fn discredited(&self) -> &[TileId] {
        &self.discredited
    }

    /// Tiles removed because their evidence evaporated, in identifier order.
    #[must_use]
    pub fn stale(&self) -> &[TileId] {
        &self.stale
    }

    /// Every tile removed in this sweep.
    pub fn removed(&self) -> impl Iterator<Item = &TileId> {
        self.discredited.iter().chain(self.stale.iter())
    }

    /// How many tiles this sweep removed.
    #[must_use]
    pub fn len(&self) -> usize {
        self.discredited.len() + self.stale.len()
    }

    /// Whether this sweep removed nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
