//! Tiles: the units a store keeps, and the candidates that want to become one.
//!
//! A [`Tile`] is one piece of knowledge with a track record. Its name is its
//! **job** (`"fire-extinguisher"`), not its composition (`"pressurised
//! non-flammable gas"`): the job is the role, and different tiles can fill the
//! same role at different scales. Tiles live in a *scope* (a room), were
//! produced by an *agent*, and carry a *payload* that is entirely the
//! application's business.
//!
//! Every tile is in one of four states:
//!
//! * [`Status::Active`] — eligible to be used and swept.
//! * [`Status::Superseded`] — a later tile was admitted by disproving this one.
//! * [`Status::Retracted`] — withdrawn by its owner or an operator.
//! * [`Status::Dead`] — removed by the [sweep](crate::SweepReport) as either
//!   stale or discredited. Dead tiles stay in the store as tombstones so their
//!   identifiers and history remain meaningful.

use alloc::{string::String, vec::Vec};
use core::fmt;

use crate::clock::Tick;
use crate::ids::{AgentId, Lineage, ScopeId, TileId};
use crate::stats::{Beta, Confidence, pow};

/// Why a tile is no longer active.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Status {
    /// Eligible for use, and for the sweep.
    Active,
    /// Disproved by the tile `by`.
    Superseded {
        /// The tile that replaced this one.
        by: TileId,
    },
    /// Withdrawn without being replaced.
    Retracted,
    /// Removed by the sweep.
    Dead {
        /// Whether the tile was forgotten or written off.
        cause: Cause,
    },
}

/// Why the sweep removed a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Cause {
    /// Its evidence evaporated: nobody refreshed it for long enough.
    Stale,
    /// Its upper credible bound fell below the discrediting threshold: it was
    /// tried enough times to conclude that it does not work.
    Discredited,
}

/// What a tile *is*, as opposed to what it says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum TileKind {
    /// An ordinary piece of knowledge.
    Claim,
    /// A room (scope) collapsed into a single handle, created by
    /// [`Store::fold`](crate::Store::fold). Its job is the room's purpose.
    FoldedScope {
        /// The scope this tile stands for.
        scope: ScopeId,
    },
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Active => f.write_str("active"),
            Self::Superseded { by } => write!(f, "superseded by {by}"),
            Self::Retracted => f.write_str("retracted"),
            Self::Dead { cause } => write!(f, "dead ({cause})"),
        }
    }
}

impl fmt::Display for Cause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Stale => "stale",
            Self::Discredited => "discredited",
        })
    }
}

impl fmt::Display for TileKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Claim => f.write_str("claim"),
            Self::FoldedScope { scope } => write!(f, "folded scope {scope}"),
        }
    }
}

/// One piece of knowledge with a track record.
///
/// Tiles are created by [`Store::admit`](crate::Store::admit); there is no public
/// constructor, because every tile must have a place in the store's history.
///
/// The payload type `P` is chosen by the application. It must be `Clone` and
/// `PartialEq` so the gate can recognise a restatement, and `Hash` if you want
/// to use [`Store::fingerprint`](crate::Store::fingerprint).
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Tile<P> {
    pub(crate) id: TileId,
    pub(crate) job: String,
    pub(crate) scope: ScopeId,
    pub(crate) origin: AgentId,
    pub(crate) kind: TileKind,
    pub(crate) payload: P,
    pub(crate) born: Tick,
    pub(crate) last_outcome: Option<Tick>,
    pub(crate) wins: u64,
    pub(crate) losses: u64,
    /// The record as pheromone: each outcome deposits one unit, and every
    /// tick evaporates a share of what is there. [`wins`](Self::wins) and
    /// [`losses`](Self::losses) keep the raw counts for audit; this is what
    /// the store ranks and sweeps on.
    pub(crate) faded: Beta,
    pub(crate) supersedes: Vec<TileId>,
    pub(crate) status: Status,
    pub(crate) pinned: bool,
    pub(crate) lineage: Lineage,
}

impl<P> Tile<P> {
    /// This tile's identifier.
    #[must_use]
    pub const fn id(&self) -> TileId {
        self.id
    }

    /// The job this tile does: its role, named by purpose.
    #[must_use]
    pub fn job(&self) -> &str {
        &self.job
    }

    /// The room this tile lives in.
    #[must_use]
    pub const fn scope(&self) -> ScopeId {
        self.scope
    }

    /// The agent that produced this tile.
    #[must_use]
    pub const fn origin(&self) -> AgentId {
        self.origin
    }

    /// Whether this is an ordinary claim or a folded room.
    #[must_use]
    pub const fn kind(&self) -> TileKind {
        self.kind
    }

    /// The application-defined content.
    #[must_use]
    pub const fn payload(&self) -> &P {
        &self.payload
    }

    /// When the tile was admitted.
    #[must_use]
    pub const fn born(&self) -> Tick {
        self.born
    }

    /// When the tile was last used, if ever.
    #[must_use]
    pub const fn last_outcome(&self) -> Option<Tick> {
        self.last_outcome
    }

    /// How many times the tile was used successfully. This is the raw count
    /// and never fades; see [`evidence`](Self::evidence) for what the store
    /// ranks the tile by.
    #[must_use]
    pub const fn wins(&self) -> u64 {
        self.wins
    }

    /// How many times the tile failed. This is the raw count.
    #[must_use]
    pub const fn losses(&self) -> u64 {
        self.losses
    }

    /// The tiles this one disproved when it was admitted.
    #[must_use]
    pub fn supersedes(&self) -> &[TileId] {
        &self.supersedes
    }

    /// The tile's current state.
    #[must_use]
    pub const fn status(&self) -> Status {
        self.status
    }

    /// Whether the tile is [`Active`](Status::Active).
    #[must_use]
    pub const fn is_active(&self) -> bool {
        matches!(self.status, Status::Active)
    }

    /// Whether the sweep is allowed to remove this tile.
    #[must_use]
    pub const fn pinned(&self) -> bool {
        self.pinned
    }

    /// Where this tile's knowledge came from.
    ///
    /// A tile discovered in this store gets a lineage derived from the
    /// store's `node_id`. A tile imported from another store keeps the
    /// lineage it arrived with, so a copy of a copy is still recognised as
    /// the same discovery. See [`Convergence`](crate::Convergence).
    #[must_use]
    pub const fn lineage(&self) -> Lineage {
        self.lineage
    }

    /// How many ticks have passed since the tile was admitted.
    #[must_use]
    pub const fn age(&self, now: Tick) -> u64 {
        now.saturating_duration_since(self.born)
    }

    /// The tile that superseded this one, if any.
    #[must_use]
    pub const fn superseded_by(&self) -> Option<TileId> {
        match self.status {
            Status::Superseded { by } => Some(by),
            _ => None,
        }
    }

    /// The record as it stands after evaporation.
    ///
    /// Every outcome deposits one unit of evidence, and every tick removes a
    /// `1 - retention` share of all of it. So a tile's evidence is an
    /// exponentially weighted record of its recent outcomes: a tile nobody
    /// uses fades toward nothing, and a tile in constant use settles at a
    /// window of about `1 / (1 - retention)` outcomes. A long history of
    /// success does not tie the store to a tile that has stopped working;
    /// one window of failures outranks it.
    ///
    /// The raw success rate ([`wins`](Self::wins), [`losses`](Self::losses))
    /// is unchanged; what the store may conclude from it is not.
    #[must_use]
    pub fn evidence(&self, retention: f64, now: Tick) -> Beta {
        let elapsed = now.saturating_duration_since(self.last_outcome.unwrap_or(self.born));
        self.faded.decayed(retention, elapsed)
    }

    /// How far the tile is from being forgotten, at `now`.
    ///
    /// This is the tile's evidence plus a unit of *novelty* that every tile is
    /// admitted with and that evaporates from the moment of admission. Without
    /// it a new tile, which has no evidence yet, would be stale at once. With
    /// it, an untried tile gets a trial period before the sweep may remove it.
    #[must_use]
    pub fn freshness(&self, retention: f64, now: Tick) -> f64 {
        let since_birth = now.saturating_duration_since(self.born);
        self.evidence(retention, now).total() + pow(retention, since_birth)
    }

    /// How well the tile can be trusted at `now`: the pessimistic end of its
    /// credible interval, on a scale of `0.0` to `1.0`.
    ///
    /// A tile is only as trusted as the worst its evidence allows at the
    /// given [`Confidence`], so a lucky start cannot outrank a long record.
    /// A tile with no evidence at all is neutral, `0.5`.
    ///
    /// The store ranks tiles by success rate ([`strength`](Self::strength)),
    /// not by this. Lower bounds are harsh on small samples: one failure
    /// drives a new tile's bound near zero, and nothing but exploration
    /// brings it back. An application that prefers that order can sort
    /// [`Store::candidates`](crate::Store::candidates) by this method.
    #[must_use]
    pub fn lower_bound(&self, retention: f64, now: Tick, confidence: Confidence) -> f64 {
        let evidence = self.evidence(retention, now);
        if evidence.total() <= 0.0 {
            return 0.5;
        }
        evidence.interval(confidence).lower
    }

    /// The evaporated success rate at `now`, on a scale of `0.0` to `1.0`.
    ///
    /// This is what the store ranks tiles by. With no evidence it is `0.5`,
    /// the neutral value, so a new tile gets its turn. See
    /// [`Beta::mean`](crate::Beta::mean); [`lower_bound`](Self::lower_bound)
    /// is the conservative alternative.
    #[must_use]
    pub fn strength(&self, retention: f64, now: Tick) -> f64 {
        self.evidence(retention, now).mean()
    }
}

/// A claim that would like to become a [`Tile`].
///
/// Build one with [`Candidate::new`], say what it disproves with
/// [`Candidate::falsifies`], and hand it to [`Store::admit`](crate::Store::admit).
///
/// # Example
///
/// ```
/// use servo_mind::{Candidate, Params, Store};
///
/// let mut store = Store::new(Params::default())?;
/// let root = store.root_scope();
/// let scout = store.agent("scout");
///
/// let water = store
///     .admit(Candidate::new("fire-extinguisher", root, scout, "water"))?
///     .id()
///     .ok_or("the seed phase admits everything")?;
///
/// // Powder displaces water for electrical fires: it must say so.
/// let powder = Candidate::new("fire-extinguisher", root, scout, "powder").falsifies([water]);
/// assert!(store.admit(powder)?.id().is_some());
/// assert!(!store.get(water).ok_or("missing tile")?.is_active());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Candidate<P> {
    pub(crate) job: String,
    pub(crate) scope: ScopeId,
    pub(crate) origin: AgentId,
    pub(crate) payload: P,
    pub(crate) supersedes: Vec<TileId>,
    pub(crate) pinned: bool,
}

impl<P> Candidate<P> {
    /// A candidate for `job` in `scope`, produced by `origin`, carrying `payload`.
    #[must_use]
    pub fn new(job: impl Into<String>, scope: ScopeId, origin: AgentId, payload: P) -> Self {
        Self {
            job: job.into(),
            scope,
            origin,
            payload,
            supersedes: Vec::new(),
            pinned: false,
        }
    }

    /// Declares that this candidate disproves the given tiles.
    ///
    /// The gate checks that each cited tile exists, is active, and fills the
    /// same job in the same scope. On admission the cited tiles become
    /// [`Superseded`](Status::Superseded). Calling this repeatedly adds to the
    /// list.
    #[must_use]
    pub fn falsifies(mut self, tiles: impl IntoIterator<Item = TileId>) -> Self {
        self.supersedes.extend(tiles);
        self
    }

    /// Asks for the tile to be protected from the sweep.
    ///
    /// A pinned tile is never removed by staleness or discrediting; it can only
    /// be superseded, retracted, or unpinned.
    #[must_use]
    pub fn pin(mut self) -> Self {
        self.pinned = true;
        self
    }

    /// The job the candidate would do.
    #[must_use]
    pub fn job(&self) -> &str {
        &self.job
    }

    /// The scope the candidate would live in.
    #[must_use]
    pub const fn scope(&self) -> ScopeId {
        self.scope
    }

    /// The agent that produced the candidate.
    #[must_use]
    pub const fn origin(&self) -> AgentId {
        self.origin
    }

    /// The candidate's content.
    #[must_use]
    pub const fn payload(&self) -> &P {
        &self.payload
    }

    /// The tiles the candidate claims to disprove.
    #[must_use]
    pub fn supersedes(&self) -> &[TileId] {
        &self.supersedes
    }

    /// Whether the candidate asks for sweep protection.
    #[must_use]
    pub const fn pinned(&self) -> bool {
        self.pinned
    }
}
