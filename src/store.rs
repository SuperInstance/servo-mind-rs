//! The store: where tiles live, age, and are replaced.
//!
//! A [`Store`] is an event-sourced, deterministic knowledge base. Every change
//! is an [`Event`] appended to a log, and the store's state is exactly the
//! result of applying that log in order. Two consequences follow:
//!
//! * [`Store::replay`] rebuilds a byte-identical store from a saved log, so a
//!   store can be persisted, shipped, or audited after the fact.
//! * There is no wall clock. Time is a logical [`Tick`] that advances once per
//!   event, so evaporation and history mean the same thing on every machine.
//!
//! # The five things a store does
//!
//! | Operation | Theory name | What it means |
//! |---|---|---|
//! | [`admit`](Store::admit) | disproof-only gate | a claim becomes a tile only if it is new, fills a vacancy, or disproves an active tile |
//! | [`record_outcome`](Store::record_outcome) | encoder tick | the tile was used; it worked or it didn't |
//! | [`sweep`](Store::sweep) | mortality sweep | tiles whose evidence evaporated, or that were shown not to work, are removed |
//! | [`fold`](Store::fold) / [`unfold`](Store::unfold) | room ↔ tile | a whole room collapses into one handle, and back |
//! | [`preview`](Store::preview) | the gate, as a question | what *would* the gate say, without changing anything |
//!
//! # Example
//!
//! ```
//! use servo_mind::{Candidate, Params, Path, Store};
//!
//! let mut store = Store::new(Params::default())?;
//! let kitchen = store.scope("kitchen", store.root_scope())?;
//! let scout = store.agent("scout");
//!
//! // Seed phase: the first few claims are admitted without needing a disproof.
//! let water = store
//!     .admit(Candidate::new("fire-extinguisher", kitchen, scout, "water"))?
//!     .id()
//!     .ok_or("seed phase admits")?;
//!
//! // Use it, and tell the store what happened.
//! store.record_outcome(water, true)?;
//! store.record_outcome(water, true)?;
//!
//! // A better extinguisher must name the one it replaces.
//! let powder = store
//!     .admit(Candidate::new("fire-extinguisher", kitchen, scout, "powder").falsifies([water]))?
//!     .id()
//!     .ok_or("falsification admits")?;
//!
//! assert_eq!(store.get(water).ok_or("missing")?.superseded_by(), Some(powder));
//! assert_eq!(store.best("fire-extinguisher", kitchen).map(|t| t.id()), Some(powder));
//!
//! // The whole history is one log; replaying it gives the same store back.
//! let events = store.events().to_vec();
//! let rebuilt = Store::replay(&events)?;
//! assert_eq!(rebuilt.fingerprint(), store.fingerprint());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use alloc::{collections::VecDeque, format, vec};

use crate::clock::Tick;
use crate::error::{Error, Result};
use crate::gate::{Admission, Path, Rejection};
use crate::ids::{AgentId, Lineage, ScopeId, TileId};
use crate::rng::{FnvHasher, Rng, split_mix64};
use crate::stats::{Beta, Confidence};
use crate::sweep::SweepReport;
use crate::tile::{Candidate, Cause, Status, Tile, TileKind};

/// The knobs a store exposes, and that the [`Servo`](crate::Servo) tunes.
///
/// Fields are public so a `Params` can be built with struct-update syntax:
/// `Params { seed_phase: 0, ..Params::default() }`. Every value is validated
/// when the store is created or the parameters are changed.
///
/// # Defaults
///
/// | Field | Default | Meaning |
/// |---|---|---|
/// | `retention` | `0.99` | one percent of a tile's evidence evaporates per tick |
/// | `min_evidence` | `0.5` | a tile is stale once less than half an outcome's worth of evidence remains |
/// | `discredit_upper` | `0.4` | a tile is discredited when even its optimistic bound is below 40% |
/// | `confidence` | `P95` | credible intervals are 95% wide |
/// | `seed_phase` | `3` | the first three tiles for each job do not need a disproof |
/// | `explore_rate` | `0.05` | the prober picks a blind spot at random 5% of the time |
/// | `outcome_window` | `256` | how many recent outcomes the servo looks at |
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Params {
    /// The fraction of a tile's evidence that survives one tick, in `(0, 1]`.
    ///
    /// Every tick evaporates this share of every tile's evidence, whether or
    /// not the tile is in use, and every event is a tick. A tile in constant
    /// use therefore carries a record of about `1 / (1 - retention)` recent
    /// outcomes: a hundred at the default. `1.0` never forgets, which also
    /// means a tile that stops working keeps its rank. `0.99` is the
    /// evaporation rate the fleet's own audit proposes as a default; whether
    /// it is the *right* default is an open question the crate's simulations
    /// explore (see `docs/RESULTS.md`).
    pub retention: f64,
    /// An unpinned active tile is stale when its remaining evidence drops
    /// below this. `0.0` disables staleness. A tile nobody uses reaches it
    /// after about `ln(min_evidence) / ln(retention)` ticks: 69 at the
    /// defaults, counting the unit of novelty every tile starts with.
    pub min_evidence: f64,
    /// A tile is discredited when the upper bound of its credible interval is
    /// below this, in `(0, 1)`.
    pub discredit_upper: f64,
    /// How wide the credible intervals are.
    pub confidence: Confidence,
    /// How many tiles for a job in a scope are admitted before the disproof
    /// rule applies to that job.
    ///
    /// A job with no active tile is always a vacancy and always admits. This
    /// is what lets the next few tiles in without naming what they beat, so
    /// a new store can be stocked with alternatives for every job: a
    /// catalog of three models per task needs a seed phase of three.
    pub seed_phase: usize,
    /// The probability that [`Prober::next`](crate::Prober::next) explores at
    /// random instead of following its desire, in `[0, 1]`.
    pub explore_rate: f64,
    /// How many recent outcomes are kept for the servo to read. At least 1.
    pub outcome_window: usize,
    /// A number that tells this store apart from the stores it exchanges
    /// tiles with.
    ///
    /// Lineages are derived from it (see [`Lineage`]). Every store in a fleet
    /// must have a different `node_id`, or a tile copied between two stores
    /// will look like two independent discoveries. The default is `0`, which
    /// is right for a store that never exports.
    pub node_id: u64,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            retention: 0.99,
            min_evidence: 0.5,
            discredit_upper: 0.4,
            confidence: Confidence::P95,
            seed_phase: 3,
            explore_rate: 0.05,
            outcome_window: 256,
            node_id: 0,
        }
    }
}

impl Params {
    /// Checks that every value is in range.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidParams`] naming the first field that is out of
    /// range.
    pub fn validate(&self) -> Result<()> {
        let finite_in = |param: &'static str, value: f64, low: f64, high: f64, low_open: bool| {
            let ok = value.is_finite()
                && value <= high
                && if low_open { value > low } else { value >= low };
            if ok {
                Ok(())
            } else {
                Err(Error::InvalidParams { param, value })
            }
        };
        finite_in("retention", self.retention, 0.0, 1.0, true)?;
        finite_in("min_evidence", self.min_evidence, 0.0, f64::MAX, false)?;
        finite_in("discredit_upper", self.discredit_upper, 0.0, 1.0, true)?;
        finite_in("explore_rate", self.explore_rate, 0.0, 1.0, false)?;
        if self.outcome_window == 0 {
            return Err(Error::InvalidParams {
                param: "outcome_window",
                value: 0.0,
            });
        }
        Ok(())
    }
}

/// One recorded use of a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Outcome {
    /// The tile that was used.
    pub tile: TileId,
    /// Whether it worked.
    pub success: bool,
    /// When it was used.
    pub at: Tick,
}

/// One change to a store. The complete history of a store is a `Vec<Event>`.
///
/// Events are produced by the store; applications read them to persist or
/// forward the history, and hand them back to [`Store::replay`]. They are
/// serializable with the `serde` feature.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Event<P> {
    /// The store's parameters were set. Always the first event in a log.
    Params {
        /// The new parameters.
        params: Params,
    },
    /// A scope was created.
    Scope {
        /// Its name, unique among its siblings.
        name: String,
        /// Its parent. `None` only for the implicit root, which has no event.
        parent: Option<ScopeId>,
    },
    /// An agent was registered.
    Agent {
        /// Its name, unique in the store.
        name: String,
        /// For an agent that stands for a foreign tile's origin: the name it
        /// has at home and the home store's `node_id`.
        home: Option<Home>,
    },
    /// A candidate was admitted as a tile, superseding `supersedes`.
    Admit {
        /// The tile's job.
        job: String,
        /// The tile's scope.
        scope: ScopeId,
        /// The tile's origin.
        origin: AgentId,
        /// The tile's content.
        payload: P,
        /// The tile's lineage. `None` means "a local discovery": the store
        /// derives one from `node_id` and the tile's identifier. An imported
        /// tile carries the lineage it arrived with.
        lineage: Option<Lineage>,
        /// Whether it is an ordinary claim or a folded scope.
        kind: TileKind,
        /// The active tiles it disproved.
        supersedes: Vec<TileId>,
        /// Whether it is protected from the sweep.
        pinned: bool,
    },
    /// A tile was used.
    Outcome {
        /// The tile.
        tile: TileId,
        /// Whether it worked.
        success: bool,
    },
    /// Evidence from another store was added to a tile, see
    /// [`Store::import`](crate::Store::import). Unlike an outcome this does
    /// not enter the servo's window: the outcomes were not observed here.
    Adopt {
        /// The tile.
        tile: TileId,
        /// The wins added.
        wins: u64,
        /// The losses added.
        losses: u64,
    },
    /// The store's whole state at one moment, written by
    /// [`Store::compact`](crate::Store::compact). Replaying a log that
    /// contains one restores the state wholesale instead of replaying the
    /// events before it.
    Checkpoint(Checkpoint<P>),
    /// A tile was withdrawn.
    Retract {
        /// The tile.
        tile: TileId,
    },
    /// A tile's sweep protection changed.
    Pin {
        /// The tile.
        tile: TileId,
        /// Whether it is now protected.
        pinned: bool,
    },
    /// The sweep removed tiles.
    Sweep {
        /// What was removed, and why.
        dead: Vec<(TileId, Cause)>,
    },
    /// Time passed without anything else happening. See [`Store::advance`].
    Tick,
    /// A scope was folded into a tile.
    Fold {
        /// The scope.
        scope: ScopeId,
        /// The tile that now stands for it.
        tile: TileId,
    },
    /// A folded scope was opened again.
    Unfold {
        /// The scope.
        scope: ScopeId,
    },
}

/// The agent that folded rooms are attributed to.
pub const FOLD_ORIGIN: &str = "servo-mind:fold";

/// The most ticks one [`advance`](Store::advance) call may apply.
///
/// Every tick is one [`Event::Tick`] in the log, so a tick count is also a
/// promise about how much memory the call will use and how long it will run.
/// This bound keeps a single call finite: a caller that needs more idle time
/// than this advances in more than one call, or uses
/// [`try_advance`](Store::try_advance) to find out before it starts.
///
/// The value sits far above any sensible use of idle time — the crate's own
/// examples advance by at most tens of thousands of ticks — and far below
/// the point where one call would exhaust memory.
pub const MAX_ADVANCE_TICKS: u64 = 1_000_000;

/// Where a foreign agent comes from: its name and store of origin.
///
/// An imported tile's origin is registered under `"<origin>@<node>"` so it
/// cannot collide with a local agent, and its home is remembered so that
/// exporting the tile again reports the original finder rather than the
/// last store it passed through.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Home {
    /// The agent's name in its home store.
    pub origin: String,
    /// The home store's `node_id`.
    pub node: u64,
}

/// A scope as stored in a [`Checkpoint`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ScopeRecord {
    /// The scope's name.
    pub name: String,
    /// Its parent. `None` for the root.
    pub parent: Option<ScopeId>,
    /// The tile it is folded into, if any.
    pub folded_into: Option<TileId>,
}

/// An agent as stored in a [`Checkpoint`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AgentRecord {
    /// The agent's name in this store.
    pub name: String,
    /// Its home, if it stands for a foreign tile's origin.
    pub home: Option<Home>,
}

/// The complete state of a store at one moment.
///
/// [`Store::compact`] writes one into the event log in place of every event
/// before it. You should not need to construct one; the type is public so a
/// log containing one can be serialized with the `serde` feature.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Checkpoint<P> {
    /// The logical clock at the checkpoint.
    pub now: Tick,
    /// How many admissions had happened.
    pub admissions: usize,
    /// Every tile the store retained, in identifier order.
    pub tiles: Vec<Tile<P>>,
    /// Every scope, in identifier order; the root is first.
    pub scopes: Vec<ScopeRecord>,
    /// Every agent, in identifier order.
    pub agents: Vec<AgentRecord>,
    /// The recent-outcome window, oldest first.
    pub outcomes: Vec<Outcome>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Scope {
    name: String,
    parent: Option<ScopeId>,
    folded_into: Option<TileId>,
}

impl<P> Checkpoint<P> {
    /// Checks that the checkpoint describes a store this crate could have
    /// produced: tile identifiers match their positions, every scope's parent
    /// comes before it, and every fold names a tile that stands for that scope.
    fn check(&self) -> core::result::Result<(), &'static str> {
        for (index, tile) in self.tiles.iter().enumerate() {
            if usize::try_from(tile.id().get()).map_err(|_| "tile index out of range")? != index {
                return Err("tile identifiers are out of order");
            }
            if let TileKind::FoldedScope { scope } = tile.kind() {
                let scope_index =
                    usize::try_from(scope.get()).map_err(|_| "scope index out of range")?;
                if scope_index >= self.scopes.len() {
                    return Err("unknown scope");
                }
            }
        }
        for (index, scope) in self.scopes.iter().enumerate() {
            if index == 0 {
                if scope.parent.is_some() {
                    return Err("the root scope has a parent");
                }
                continue;
            }
            let parent = scope.parent.ok_or("a child scope has no parent")?;
            if usize::try_from(parent.get()).map_err(|_| "scope index out of range")? >= index {
                return Err("a scope's parent does not precede it");
            }
            if let Some(tile) = scope.folded_into {
                let tile_index =
                    usize::try_from(tile.get()).map_err(|_| "tile index out of range")?;
                match self.tiles.get(tile_index) {
                    Some(tile)
                        if tile.kind()
                            == (TileKind::FoldedScope {
                                scope: ScopeId::from_raw(index as u64),
                            }) => {}
                    _ => return Err("a fold does not name a tile standing for its scope"),
                }
            }
        }
        Ok(())
    }
}

/// A count of what a store holds, for logs and metrics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Summary {
    /// Tiles that can still be chosen.
    pub active: usize,
    /// Tiles displaced by a later tile that disproved them.
    pub superseded: usize,
    /// Tiles withdrawn by a caller.
    pub retracted: usize,
    /// Tiles the sweep forgot.
    pub stale: usize,
    /// Tiles the sweep wrote off.
    pub discredited: usize,
    /// How many scopes exist, the root included.
    pub scopes: usize,
    /// How many agents are registered.
    pub agents: usize,
    /// How many events the log holds.
    pub events: u64,
}

/// An event-sourced, deterministic store of tiles with a gate and a sweep.
///
/// See the [module documentation](self) for an overview.
#[derive(Clone, Debug)]
pub struct Store<P> {
    params: Params,
    now: Tick,
    admissions: usize,
    tiles: Vec<Tile<P>>,
    pub(crate) slots: BTreeMap<(ScopeId, u64), Vec<TileId>>,
    pub(crate) scopes: Vec<Scope>,
    scope_index: BTreeMap<(Option<ScopeId>, String), ScopeId>,
    agents: Vec<AgentRecord>,
    agent_index: BTreeMap<String, AgentId>,
    outcomes: VecDeque<Outcome>,
    log: Vec<Event<P>>,
}

impl<P> Store<P> {
    /// A stable 64-bit key for a job name. Collisions are harmless: every
    /// lookup also compares the name itself.
    fn slot_key(scope: ScopeId, job: &str) -> (ScopeId, u64) {
        use core::hash::Hasher as _;
        let mut hasher = FnvHasher::default();
        hasher.write(job.as_bytes());
        (scope, split_mix64(hasher.finish()))
    }

    fn empty() -> Self {
        Self {
            params: Params::default(),
            now: Tick::ZERO,
            admissions: 0,
            tiles: Vec::new(),
            slots: BTreeMap::new(),
            scopes: vec![Scope {
                name: String::from("root"),
                parent: None,
                folded_into: None,
            }],
            scope_index: BTreeMap::new(),
            agents: Vec::new(),
            agent_index: BTreeMap::new(),
            outcomes: VecDeque::new(),
            log: Vec::new(),
        }
    }

    // ----- reading state --------------------------------------------------

    /// The store's current parameters.
    #[must_use]
    pub fn params(&self) -> &Params {
        &self.params
    }

    /// The store's logical clock: how many events have happened.
    #[must_use]
    pub const fn now(&self) -> Tick {
        self.now
    }

    /// The tile with this identifier, including tiles that are no longer active.
    #[must_use]
    pub fn get(&self, id: TileId) -> Option<&Tile<P>> {
        self.tiles.get(usize::try_from(id.get()).ok()?)
    }

    /// Every tile the store retains, in identifier order, including tombstones.
    pub fn iter(&self) -> impl Iterator<Item = &Tile<P>> {
        self.tiles.iter()
    }

    /// Every active tile, in identifier order.
    pub fn active(&self) -> impl Iterator<Item = &Tile<P>> {
        self.tiles.iter().filter(|tile| tile.is_active())
    }

    /// How many tiles the store retains, including tombstones.
    #[must_use]
    pub fn len(&self) -> usize {
        self.tiles.len()
    }

    /// Whether the store retains no tiles at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// How many tiles are active.
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.active().count()
    }

    /// The active tiles that do `job` in `scope`, strongest first.
    ///
    /// Strength is the evaporated success rate ([`Tile::strength`]): the
    /// success rate of roughly the last `1 / (1 - retention)` outcomes. With
    /// no evidence a tile is neutral, `0.5`, so every new tile gets its turn
    /// before a tile whose record is poor and after one whose record is good.
    /// Ties are broken by identifier, so the order is deterministic.
    ///
    /// A short, fresh record can outrank a long, stale one: each tile's
    /// evidence fades with its own age, so a 180-win record nobody has used
    /// for a few hundred ticks sinks toward the neutral prior while a fresh
    /// four-of-four stays high. At equal fade the long record always wins
    /// (181/202 beats 5/6). Exploration bounds the cost of fresh tiles
    /// getting their turn, and an application that wants a more conservative
    /// order can sort the result by [`Tile::lower_bound`] itself.
    #[must_use]
    pub fn candidates(&self, job: &str, scope: ScopeId) -> Vec<&Tile<P>> {
        let retention = self.params.retention;
        let now = self.now;
        let mut found: Vec<&Tile<P>> = self
            .slots
            .get(&Self::slot_key(scope, job))
            .into_iter()
            .flatten()
            .filter_map(|id| self.get(*id))
            .filter(|tile| tile.is_active() && tile.job == job)
            .collect();
        found.sort_by(|a, b| {
            b.strength(retention, now)
                .total_cmp(&a.strength(retention, now))
                .then_with(|| a.id().cmp(&b.id()))
        });
        found
    }

    /// The strongest active tile that does `job` in `scope`, if any.
    ///
    /// This is the lookup-by-role the theory calls *job naming*: ask for a
    /// fire-extinguisher and get whichever active tile currently fills that
    /// role best.
    #[must_use]
    pub fn best(&self, job: &str, scope: ScopeId) -> Option<&Tile<P>> {
        let mut found = self.candidates(job, scope);
        if found.is_empty() {
            None
        } else {
            let best = found.swap_remove(0);
            Some(best)
        }
    }

    /// Picks the tile to use for `job` in `scope`.
    ///
    /// This is the read half of the loop every deployment runs: choose, act,
    /// [`record_outcome`](Self::record_outcome). Usually it returns the
    /// strongest active candidate, the same tile as [`best`](Self::best). With
    /// probability [`Params::explore_rate`] it returns a uniformly random
    /// active candidate instead. That share is the theory's explorer role: a
    /// store that only ever follows its strongest tile never finds out that
    /// the trail moved.
    ///
    /// The servo raises the exploration rate when the store is struggling
    /// and lowers it when the store is doing well, so `choose` adapts without
    /// the caller changing anything.
    ///
    /// Returns `None` when no active tile does the job in the scope.
    #[must_use]
    pub fn choose(&self, job: &str, scope: ScopeId, rng: &mut Rng) -> Option<&Tile<P>> {
        let found = self.candidates(job, scope);
        if found.is_empty() {
            return None;
        }
        let index = if rng.next_f64() < self.params.explore_rate {
            rng.next_index(found.len()).unwrap_or(0)
        } else {
            0
        };
        found.get(index).copied()
    }

    /// The scope every other scope descends from.
    #[must_use]
    pub const fn root_scope(&self) -> ScopeId {
        ScopeId::from_raw(0)
    }

    /// The name of a scope.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownScope`] if the store never issued this identifier.
    pub fn scope_name(&self, scope: ScopeId) -> Result<&str> {
        self.scopes
            .get(
                usize::try_from(scope.get())
                    .ok()
                    .ok_or(Error::UnknownScope { id: scope })?,
            )
            .map(|s| s.name.as_str())
            .ok_or(Error::UnknownScope { id: scope })
    }

    /// A scope's parent. The root's parent is `None`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownScope`] if the store never issued this identifier.
    pub fn scope_parent(&self, scope: ScopeId) -> Result<Option<ScopeId>> {
        self.scope_record(scope).map(|s| s.parent)
    }

    /// Every scope, in identifier order, as `(id, name, parent)`.
    pub fn scopes(&self) -> impl Iterator<Item = (ScopeId, &str, Option<ScopeId>)> {
        self.scopes.iter().enumerate().map(|(index, scope)| {
            let id = ScopeId::from_raw(index as u64);
            (id, scope.name.as_str(), scope.parent)
        })
    }

    /// The name of an agent.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownAgent`] if the store never issued this identifier.
    pub fn agent_name(&self, agent: AgentId) -> Result<&str> {
        self.agents
            .get(
                usize::try_from(agent.get())
                    .ok()
                    .ok_or(Error::UnknownAgent { id: agent })?,
            )
            .map(|record| record.name.as_str())
            .ok_or(Error::UnknownAgent { id: agent })
    }

    /// How many agents are registered.
    #[must_use]
    pub fn agent_count(&self) -> usize {
        self.agents.len()
    }

    /// The most recent outcomes, oldest first, up to `outcome_window` of them.
    pub fn recent_outcomes(&self) -> impl Iterator<Item = &Outcome> {
        self.outcomes.iter()
    }

    /// The store's complete event log.
    #[must_use]
    pub fn events(&self) -> &[Event<P>] {
        &self.log
    }

    fn scope_record(&self, scope: ScopeId) -> Result<&Scope> {
        self.scopes
            .get(
                usize::try_from(scope.get())
                    .ok()
                    .ok_or(Error::UnknownScope { id: scope })?,
            )
            .ok_or(Error::UnknownScope { id: scope })
    }

    /// Every tile that lives directly in `scope`, in identifier order,
    /// including tiles that are no longer active.
    pub fn tiles_in(&self, scope: ScopeId) -> impl Iterator<Item = &Tile<P>> {
        self.tiles.iter().filter(move |tile| tile.scope == scope)
    }

    /// Every active tile that lives directly in `scope`, strongest first
    /// (by [`Tile::strength`], as [`candidates`](Self::candidates)).
    #[must_use]
    pub fn active_in(&self, scope: ScopeId) -> Vec<&Tile<P>> {
        let retention = self.params.retention;
        let now = self.now;
        let mut found: Vec<&Tile<P>> = self
            .tiles_in(scope)
            .filter(|tile| tile.is_active())
            .collect();
        found.sort_by(|a, b| {
            b.strength(retention, now)
                .total_cmp(&a.strength(retention, now))
                .then_with(|| a.id().cmp(&b.id()))
        });
        found
    }

    /// Every tile, in any state, whose payload is equal to `payload`.
    pub fn find(&self, payload: &P) -> impl Iterator<Item = &Tile<P>>
    where
        P: PartialEq,
    {
        self.tiles
            .iter()
            .filter(move |tile| &tile.payload == payload)
    }

    /// The names of `scope` and its ancestors, the root excluded, outermost
    /// first: `["kitchen", "under-the-sink"]`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownScope`] if the identifier was never issued.
    pub fn scope_path(&self, scope: ScopeId) -> Result<Vec<String>> {
        let mut names = Vec::new();
        let mut current = scope;
        while current != self.root_scope() {
            let record = self.scope_record(current)?;
            names.push(record.name.clone());
            current = record.parent.ok_or(Error::UnknownScope { id: scope })?;
        }
        names.reverse();
        Ok(names)
    }

    /// A count of what the store holds.
    #[must_use]
    pub fn summary(&self) -> Summary {
        let mut summary = Summary {
            scopes: self.scopes.len(),
            agents: self.agents.len(),
            events: self.log.len() as u64,
            ..Summary::default()
        };
        for tile in &self.tiles {
            match tile.status {
                Status::Active => summary.active += 1,
                Status::Superseded { .. } => summary.superseded += 1,
                Status::Retracted => summary.retracted += 1,
                Status::Dead {
                    cause: Cause::Stale,
                } => summary.stale += 1,
                Status::Dead {
                    cause: Cause::Discredited,
                } => summary.discredited += 1,
            }
        }
        summary
    }

    /// A 64-bit digest of the store's state, for equality checks and tests.
    ///
    /// Two stores with the same fingerprint hold the same tiles in the same
    /// states at the same tick with the same parameters. The digest is FNV-1a
    /// and is not collision-resistant; it is a testing aid, not a security
    /// feature.
    #[must_use]
    pub fn fingerprint(&self) -> u64
    where
        P: core::hash::Hash,
    {
        use core::hash::Hasher as _;
        fn number(hasher: &mut FnvHasher, value: u64) {
            hasher.write(&value.to_le_bytes());
        }
        fn float(hasher: &mut FnvHasher, value: f64) {
            hasher.write(&value.to_bits().to_le_bytes());
        }
        let mut hasher = FnvHasher::default();
        number(&mut hasher, self.now.get());
        number(&mut hasher, self.admissions as u64);
        float(&mut hasher, self.params.retention);
        float(&mut hasher, self.params.min_evidence);
        float(&mut hasher, self.params.discredit_upper);
        number(&mut hasher, self.params.confidence.z().to_bits());
        number(&mut hasher, self.params.seed_phase as u64);
        float(&mut hasher, self.params.explore_rate);
        number(&mut hasher, self.params.outcome_window as u64);
        number(&mut hasher, self.params.node_id);
        number(&mut hasher, self.agents.len() as u64);
        for agent in &self.agents {
            hasher.write(agent.name.as_bytes());
            match &agent.home {
                Some(home) => {
                    hasher.write(home.origin.as_bytes());
                    number(&mut hasher, home.node);
                }
                None => number(&mut hasher, u64::MAX),
            }
        }
        for tile in &self.tiles {
            number(&mut hasher, tile.id.get());
            hasher.write(tile.job.as_bytes());
            number(&mut hasher, tile.scope.get());
            number(&mut hasher, tile.origin.get());
            number(&mut hasher, tile.lineage.get());
            number(
                &mut hasher,
                match tile.kind {
                    TileKind::Claim => 0,
                    TileKind::FoldedScope { scope } => scope.get() ^ 0x5555_5555_5555_5555,
                },
            );
            tile.payload.hash(&mut hasher);
            number(&mut hasher, tile.born.get());
            number(&mut hasher, tile.last_outcome.map_or(u64::MAX, Tick::get));
            number(&mut hasher, tile.wins);
            number(&mut hasher, tile.losses);
            number(&mut hasher, tile.faded.wins().to_bits());
            number(&mut hasher, tile.faded.losses().to_bits());
            for cited in &tile.supersedes {
                number(&mut hasher, cited.get());
            }
            match tile.status {
                Status::Active => number(&mut hasher, 1),
                Status::Superseded { by } => {
                    number(&mut hasher, 2);
                    number(&mut hasher, by.get());
                }
                Status::Retracted => number(&mut hasher, 3),
                Status::Dead { cause } => number(
                    &mut hasher,
                    match cause {
                        Cause::Stale => 4,
                        Cause::Discredited => 5,
                    },
                ),
            }
            number(&mut hasher, u64::from(tile.pinned));
        }
        for scope in &self.scopes {
            hasher.write(scope.name.as_bytes());
            number(&mut hasher, scope.parent.map_or(u64::MAX, ScopeId::get));
            number(&mut hasher, scope.folded_into.map_or(u64::MAX, TileId::get));
        }
        hasher.finish()
    }
}

impl<P: Clone + PartialEq> Default for Store<P> {
    fn default() -> Self {
        // The default parameters are valid by construction, so this cannot fail.
        let mut store = Self::empty();
        store.apply(Event::Params {
            params: Params::default(),
        });
        store
    }
}

impl<P: Clone + PartialEq> Store<P> {
    /// Finds or creates the scope at `path`, creating missing ancestors.
    ///
    /// This is the addressing scheme [`Store::export`](crate::Store::export)
    /// uses, so a tile can be sent to a store that has never heard of its
    /// room. An empty path is the root scope.
    ///
    /// # Errors
    ///
    /// Returns an error if a name in the path conflicts with a tile's
    /// identifier space, which cannot happen for names chosen by callers.
    pub fn scope_from_path(&mut self, path: &[String]) -> Result<ScopeId> {
        let mut scope = self.root_scope();
        for name in path {
            scope = self.scope(name.clone(), scope)?;
        }
        Ok(scope)
    }

    /// Finds or creates the scope at `path`, creating missing ancestors.
    ///
    /// The same as [`scope_from_path`](Self::scope_from_path) for callers
    /// that have the names as string literals rather than owned strings.
    ///
    /// # Errors
    ///
    /// Returns an error if a name in the path conflicts with a tile's
    /// identifier space, which cannot happen for names chosen by callers.
    pub fn scope_from_names(&mut self, path: &[&str]) -> Result<ScopeId> {
        let mut scope = self.root_scope();
        for name in path {
            scope = self.scope(String::from(*name), scope)?;
        }
        Ok(scope)
    }

    /// The scope a path names, if this store already has every name on it.
    ///
    /// Unlike [`scope_from_path`](Self::scope_from_path) this creates
    /// nothing: a path that is only partly here has no scope to return.
    pub(crate) fn existing_scope_path(&self, path: &[String]) -> Option<ScopeId> {
        let mut scope = self.root_scope();
        for name in path {
            let key = (Some(scope), name.clone());
            scope = *self.scope_index.get(&key)?;
        }
        Some(scope)
    }

    /// Creates an empty store with the given parameters.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidParams`] if any parameter is out of range.
    pub fn new(params: Params) -> Result<Self> {
        params.validate()?;
        let mut store = Self::empty();
        store.apply(Event::Params { params });
        Ok(store)
    }

    /// Rebuilds a store from its event log.
    ///
    /// The result is identical to the store that produced the log: same tiles,
    /// same identifiers, same logical clock. This is how a store is loaded
    /// from disk or received from another process.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Replay`] if the log does not start with a
    /// [`Params`](Event::Params) event, references an identifier before it
    /// was created, or contains an out-of-range parameter.
    pub fn replay(log: &[Event<P>]) -> Result<Self> {
        let Some(Event::Params { .. }) = log.first() else {
            return Err(Error::Replay {
                at: 0,
                reason: "log does not start with a parameters event",
            });
        };
        let mut store = Self::empty();
        for (at, event) in log.iter().enumerate() {
            store
                .check(event)
                .map_err(|reason| Error::Replay { at, reason })?;
            store.apply(event.clone());
        }
        Ok(store)
    }

    // ----- writing state --------------------------------------------------

    /// Lets `ticks` of idle time pass.
    ///
    /// Evidence evaporates with logical time, and time only moves when an
    /// event is applied, so a store that is not used for a while must be able
    /// to say so; otherwise nothing would ever go stale while it sits idle.
    /// Each tick is one [`Event::Tick`] in the log, so replay reproduces the
    /// pause exactly. A tick is also the unit for making a store forget
    /// faster than its event rate: a store that wants to re-rank tiles on its
    /// last fifty outcomes can call `advance(1)` after each outcome.
    ///
    /// The call is bounded: it applies at most [`MAX_ADVANCE_TICKS`] ticks,
    /// because each tick is also an event in the log. A caller that needs
    /// more idle time than that advances in more than one call.
    ///
    /// # Panics
    ///
    /// Panics if `ticks` is larger than [`MAX_ADVANCE_TICKS`]. The panic
    /// is deliberate and immediate: an unbounded count would otherwise grow
    /// the log without limit and never return. Use
    /// [`try_advance`](Self::try_advance) when the count comes from
    /// outside the program and a report is better than a panic.
    pub fn advance(&mut self, ticks: u64) {
        assert!(
            ticks <= MAX_ADVANCE_TICKS,
            "advance({ticks}) is above the maximum of {MAX_ADVANCE_TICKS} ticks"
        );
        for _ in 0..ticks {
            self.apply(Event::Tick);
        }
    }

    /// Lets `ticks` of idle time pass, if the count is within bounds.
    ///
    /// This is the bounded version of [`advance`](Self::advance): it checks
    /// the count first and reports an over-large one instead of panicking.
    /// A count within bounds behaves exactly as `advance` does.
    ///
    /// # Errors
    ///
    /// Returns `Err` with a short reason if `ticks` is larger than
    /// [`MAX_ADVANCE_TICKS`]. The store is left untouched in that case.
    pub fn try_advance(&mut self, ticks: u64) -> core::result::Result<(), &'static str> {
        if ticks > MAX_ADVANCE_TICKS {
            return Err("ticks are above the maximum advance");
        }
        self.advance(ticks);
        Ok(())
    }

    /// Replaces the store's parameters.
    ///
    /// The [`Servo`](crate::Servo) calls this between epochs. Changing
    /// parameters mid-epoch is allowed, but an agent that learns from the gate
    /// will learn faster if the rules hold still for a while at a time.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidParams`] if any parameter is out of range.
    pub fn set_params(&mut self, params: Params) -> Result<()> {
        params.validate()?;
        self.apply(Event::Params { params });
        Ok(())
    }

    /// Finds or creates the scope called `name` under `parent`.
    ///
    /// Names are unique among siblings. Asking twice for the same name returns
    /// the same identifier.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownScope`] if `parent` was never issued.
    pub fn scope(&mut self, name: impl Into<String>, parent: ScopeId) -> Result<ScopeId> {
        let name = name.into();
        self.scope_record(parent)?;
        let key = (Some(parent), name.clone());
        if let Some(id) = self.scope_index.get(&key) {
            return Ok(*id);
        }
        self.apply(Event::Scope {
            name,
            parent: Some(parent),
        });
        Ok(self.scope_index[&key])
    }

    /// Finds or registers the agent called `name`.
    ///
    /// Names are unique in the store. Asking twice for the same name returns
    /// the same identifier. Registering an agent is infallible because an
    /// agent is nothing but a name to attribute tiles to.
    pub fn agent(&mut self, name: impl Into<String>) -> AgentId {
        let name = name.into();
        if let Some(id) = self.agent_index.get(&name) {
            return *id;
        }
        self.apply(Event::Agent {
            name: name.clone(),
            home: None,
        });
        self.agent_index[&name]
    }

    /// The home of the agent a tile came from, for
    /// [`export`](crate::Store::export): the original finder for an imported
    /// tile, or the agent's own name and this store for a local one.
    pub(crate) fn home_of(&self, agent: AgentId) -> Result<Home> {
        let index = usize::try_from(agent.get())
            .ok()
            .ok_or(Error::UnknownAgent { id: agent })?;
        let record = self
            .agents
            .get(index)
            .ok_or(Error::UnknownAgent { id: agent })?;
        Ok(record.home.clone().unwrap_or_else(|| Home {
            origin: record.name.clone(),
            node: self.params.node_id,
        }))
    }

    /// Registers a foreign agent under `"<origin>@<node>"`, remembering its
    /// home. Used by [`import`](crate::Store::import).
    pub(crate) fn foreign_agent(&mut self, home: Home) -> AgentId {
        let name = format!("{}@{}", home.origin, home.node);
        if let Some(id) = self.agent_index.get(&name) {
            return *id;
        }
        self.apply(Event::Agent {
            name: name.clone(),
            home: Some(home),
        });
        self.agent_index[&name]
    }

    /// Asks the gate what it would do with `candidate`, without changing anything.
    ///
    /// The returned identifier for an admitted candidate is the one the tile
    /// would receive. The verdict depends only on the store's current state.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownScope`] or [`Error::UnknownAgent`] if the
    /// candidate refers to an identifier this store never issued.
    pub fn preview(&self, candidate: &Candidate<P>) -> Result<Admission> {
        self.scope_record(candidate.scope)?;
        self.agent_name(candidate.origin)?;
        Ok(self.verdict(
            candidate.job(),
            Some(candidate.scope()),
            candidate.payload(),
            candidate.supersedes(),
        ))
    }

    /// The gate's verdict on a claim, without asking whether the claim's
    /// scope and origin exist yet.
    ///
    /// A scope of `None` is a room this store has never heard of: it holds
    /// no tiles, so it is judged as empty. That is what lets an import ask
    /// the gate before it creates the room a bundle names.
    pub(crate) fn verdict(
        &self,
        job: &str,
        scope: Option<ScopeId>,
        payload: &P,
        supersedes: &[TileId],
    ) -> Admission {
        if job.is_empty() {
            return Admission::Rejected(Rejection::EmptyJob);
        }
        let active: Vec<&Tile<P>> = match scope {
            Some(scope) => self.active_in_slot(job, scope),
            None => Vec::new(),
        };
        if let Some(existing) = active.iter().find(|tile| tile.payload() == payload) {
            return Admission::Rejected(Rejection::Restatement {
                existing: existing.id(),
            });
        }
        let id = TileId::from_raw(self.tiles.len() as u64);
        let mut cited: Vec<TileId> = Vec::new();
        for cited_id in supersedes {
            let Some(tile) = self.get(*cited_id) else {
                return Admission::Rejected(Rejection::UnknownCitation { cited: *cited_id });
            };
            if !tile.is_active() {
                return Admission::Rejected(Rejection::StaleCitation { cited: *cited_id });
            }
            if tile.job != job || Some(tile.scope) != scope {
                return Admission::Rejected(Rejection::ForeignCitation { cited: *cited_id });
            }
            if !cited.contains(cited_id) {
                cited.push(*cited_id);
            }
        }
        let path = if !cited.is_empty() {
            Path::Falsifies(cited)
        } else if let Some(predecessor) =
            scope.and_then(|scope| self.dead_in_slot_with(job, scope, payload))
        {
            Path::Rediscovered { predecessor }
        } else if active.is_empty() {
            Path::Vacancy
        } else if scope.is_some_and(|scope| self.seeded_in(job, scope) < self.params.seed_phase) {
            Path::Seed
        } else {
            return Admission::Rejected(Rejection::NoDisproof);
        };
        Admission::Admitted { id, path }
    }

    /// How many tiles have ever been admitted for `job` in `scope`, counted
    /// together with the ones the sweep has removed.
    fn seeded_in(&self, job: &str, scope: ScopeId) -> usize {
        self.slots
            .get(&Self::slot_key(scope, job))
            .map_or(0, Vec::len)
    }

    /// Runs the gate on `candidate` and, if it admits it, adds the tile.
    ///
    /// A rejected candidate is reported in the `Ok` arm; see
    /// [`gate`](crate::gate) for why. Nothing is logged for a rejection.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownScope`] or [`Error::UnknownAgent`] if the
    /// candidate refers to an identifier this store never issued.
    pub fn admit(&mut self, candidate: Candidate<P>) -> Result<Admission> {
        self.admit_with_lineage(candidate, None)
    }

    /// [`admit`](Self::admit) with an explicit lineage, for imports.
    pub(crate) fn admit_with_lineage(
        &mut self,
        candidate: Candidate<P>,
        lineage: Option<Lineage>,
    ) -> Result<Admission> {
        let verdict = self.preview(&candidate)?;
        let Admission::Admitted { id, path } = verdict else {
            return Ok(verdict);
        };
        let supersedes = match &path {
            Path::Falsifies(cited) => cited.clone(),
            Path::Seed | Path::Vacancy | Path::Rediscovered { .. } => Vec::new(),
        };
        self.apply(Event::Admit {
            job: candidate.job,
            scope: candidate.scope,
            origin: candidate.origin,
            payload: candidate.payload,
            kind: TileKind::Claim,
            supersedes,
            pinned: candidate.pinned,
            lineage,
        });
        Ok(Admission::Admitted { id, path })
    }

    /// Records that a tile was used, and whether it worked.
    ///
    /// This is the encoder tick: the one piece of information the whole loop
    /// turns on. Outcomes may be recorded for tiles that have been superseded
    /// or retracted (a lagging process may still report one), but not for
    /// tiles the sweep has removed.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownTile`] if the identifier was never issued, or
    /// [`Error::NotActive`] if the tile has been swept.
    pub fn record_outcome(&mut self, tile: TileId, success: bool) -> Result<()> {
        match self.get(tile).map(Tile::status) {
            None => return Err(Error::UnknownTile { id: tile }),
            Some(Status::Dead { .. }) => return Err(Error::NotActive { id: tile }),
            Some(_) => {}
        }
        self.apply(Event::Outcome { tile, success });
        Ok(())
    }

    /// Withdraws an active tile.
    ///
    /// A retracted tile is not replaced: nothing is revived, and the job it
    /// filled becomes vacant again. Use this when a tile turns out to be wrong
    /// for reasons the outcomes cannot show.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownTile`] if the identifier was never issued, or
    /// [`Error::NotActive`] if the tile is already superseded, retracted, or dead.
    pub fn retract(&mut self, tile: TileId) -> Result<()> {
        if !self.get(tile).is_some_and(Tile::is_active) {
            return Err(self.inactive_or_unknown(tile));
        }
        self.apply(Event::Retract { tile });
        Ok(())
    }

    /// Protects a tile from the sweep, or removes the protection.
    ///
    /// A pinned tile is never removed by staleness or discrediting. Seed
    /// knowledge that must survive a quiet period belongs here.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownTile`] if the identifier was never issued, or
    /// [`Error::NotActive`] if the tile is no longer active.
    pub fn pin(&mut self, tile: TileId, pinned: bool) -> Result<()> {
        if !self.get(tile).is_some_and(Tile::is_active) {
            return Err(self.inactive_or_unknown(tile));
        }
        self.apply(Event::Pin { tile, pinned });
        Ok(())
    }

    /// Removes tiles that are stale or discredited.
    ///
    /// See the [`sweep`](crate::sweep) module for the two rules. Superseded,
    /// retracted, and pinned tiles are left alone. The report lists what was
    /// removed; the tiles remain in the store as
    /// [`Dead`](Status::Dead) tombstones.
    pub fn sweep(&mut self) -> SweepReport {
        let retention = self.params.retention;
        let min_evidence = self.params.min_evidence;
        let discredit_upper = self.params.discredit_upper;
        let confidence = self.params.confidence;
        let now = self.now;
        let mut discredited = Vec::new();
        let mut stale = Vec::new();
        for tile in &self.tiles {
            if !tile.is_active() || tile.pinned {
                continue;
            }
            let evidence = tile.evidence(retention, now);
            if tile.freshness(retention, now) < min_evidence {
                stale.push(tile.id());
            } else if evidence.interval(confidence).upper < discredit_upper {
                discredited.push(tile.id());
            }
        }
        let mut dead: Vec<(TileId, Cause)> = stale.iter().map(|id| (*id, Cause::Stale)).collect();
        dead.extend(discredited.iter().map(|id| (*id, Cause::Discredited)));
        let report = SweepReport::new(discredited, stale);
        if !dead.is_empty() {
            self.apply(Event::Sweep { dead });
        }
        report
    }

    /// Collapses a scope into a single tile that lives in its parent scope.
    ///
    /// The tile's job is the scope's name: the room's purpose, not its
    /// contents. It is protected from the sweep, because it is a handle rather
    /// than a claim, and it carries `payload` for the application's own use.
    /// Folding an already-folded scope returns the existing tile.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownScope`] if the identifier was never issued, or
    /// [`Error::CannotFoldRoot`] for the root scope, which has no parent to
    /// hold the tile.
    pub fn fold(&mut self, scope: ScopeId, payload: P) -> Result<TileId> {
        if scope == self.root_scope() {
            return Err(Error::CannotFoldRoot);
        }
        if let Some(existing) = self.scope_record(scope)?.folded_into {
            return Ok(existing);
        }
        let record = self.scope_record(scope)?;
        let parent = record.parent.ok_or(Error::CannotFoldRoot)?;
        let name = record.name.clone();
        // Folded tiles are the store's own doing, so they carry a dedicated
        // origin. Registering it keeps the log self-consistent: every agent an
        // event refers to has an event of its own.
        let origin = self.agent(FOLD_ORIGIN);
        self.apply(Event::Admit {
            job: name,
            scope: parent,
            origin,
            payload,
            kind: TileKind::FoldedScope { scope },
            supersedes: Vec::new(),
            pinned: true,
            lineage: None,
        });
        let tile = TileId::from_raw(self.tiles.len() as u64 - 1);
        self.apply(Event::Fold { scope, tile });
        Ok(tile)
    }

    /// Opens a folded scope again, returning the scope the tile stood for.
    ///
    /// The scope's contents are untouched: folding never moved them. The tile
    /// itself remains until it is retracted or superseded. Unfolding a scope
    /// that is already open does nothing and logs nothing.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownTile`] if the identifier was never issued, or
    /// [`Error::NotAFoldedScope`] if the tile is an ordinary claim.
    pub fn unfold(&mut self, tile: TileId) -> Result<ScopeId> {
        match self.get(tile).map(Tile::kind) {
            Some(TileKind::FoldedScope { scope }) => {
                if self.is_folded(scope).is_some() {
                    self.apply(Event::Unfold { scope });
                }
                Ok(scope)
            }
            Some(TileKind::Claim) => Err(Error::NotAFoldedScope { id: tile }),
            None => Err(Error::UnknownTile { id: tile }),
        }
    }

    /// The tile a scope is currently folded into, if any.
    #[must_use]
    pub fn is_folded(&self, scope: ScopeId) -> Option<TileId> {
        self.scopes
            .get(usize::try_from(scope.get()).ok()?)
            .and_then(|s| s.folded_into)
    }

    // ----- internals ------------------------------------------------------

    /// Replaces every event in the log so far with one checkpoint.
    ///
    /// The store's state does not change, and its logical clock does not
    /// advance: a checkpoint *is* the history it replaces. What changes is
    /// the log, which becomes two events long. Returns how many events were
    /// replaced.
    ///
    /// Compacting is how a long-running store keeps a bounded log. Compact
    /// whenever the log grows past what you want to persist, and keep
    /// compacting at the same interval so the log stays bounded.
    ///
    /// # Example
    ///
    /// ```
    /// use servo_mind::{Params, Store};
    ///
    /// let mut store = Store::<u8>::default();
    /// for _ in 0..100 {
    ///     store.advance(1);
    /// }
    /// assert_eq!(store.events().len(), 101);
    /// let replaced = store.compact();
    /// assert_eq!(replaced, 101);
    /// assert_eq!(store.events().len(), 2);
    ///
    /// // The compacted store is the same store, and its log still replays.
    /// let rebuilt = Store::replay(store.events())?;
    /// assert_eq!(rebuilt.fingerprint(), store.fingerprint());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn compact(&mut self) -> usize {
        let checkpoint = Checkpoint {
            now: self.now,
            admissions: self.admissions,
            tiles: self.tiles.clone(),
            scopes: self
                .scopes
                .iter()
                .map(|scope| ScopeRecord {
                    name: scope.name.clone(),
                    parent: scope.parent,
                    folded_into: scope.folded_into,
                })
                .collect(),
            agents: self.agents.clone(),
            outcomes: self.outcomes.iter().copied().collect(),
        };
        let replaced = self.log.len();
        let params = self.params.clone();
        self.log.clear();
        self.log.push(Event::Params { params });
        self.log.push(Event::Checkpoint(checkpoint));
        replaced
    }

    /// Rebuilds the store's state from a checkpoint. Indexes are rebuilt
    /// from the tiles rather than stored in the checkpoint.
    fn restore(&mut self, checkpoint: &Checkpoint<P>) {
        self.now = checkpoint.now;
        self.admissions = checkpoint.admissions;
        self.tiles.clone_from(&checkpoint.tiles);
        self.scopes = checkpoint
            .scopes
            .iter()
            .map(|record| Scope {
                name: record.name.clone(),
                parent: record.parent,
                folded_into: record.folded_into,
            })
            .collect();
        self.scope_index = self
            .scopes
            .iter()
            .enumerate()
            .map(|(index, scope)| {
                let key = (scope.parent, scope.name.clone());
                (key, ScopeId::from_raw(index as u64))
            })
            .collect();
        self.agents.clone_from(&checkpoint.agents);
        self.agent_index = self
            .agents
            .iter()
            .enumerate()
            .map(|(index, record)| (record.name.clone(), AgentId::from_raw(index as u64)))
            .collect();
        self.slots.clear();
        for tile in &self.tiles {
            self.slots
                .entry(Self::slot_key(tile.scope, &tile.job))
                .or_default()
                .push(tile.id);
        }
        self.outcomes = checkpoint.outcomes.iter().copied().collect();
        while self.outcomes.len() > self.params.outcome_window {
            self.outcomes.pop_front();
        }
    }

    /// Adds evidence observed elsewhere to a tile. See
    /// [`import`](crate::Store::import).
    pub(crate) fn adopt(&mut self, tile: TileId, wins: u64, losses: u64) {
        self.apply(Event::Adopt { tile, wins, losses });
    }

    fn inactive_or_unknown(&self, tile: TileId) -> Error {
        if self.get(tile).is_some() {
            Error::NotActive { id: tile }
        } else {
            Error::UnknownTile { id: tile }
        }
    }

    fn active_in_slot(&self, job: &str, scope: ScopeId) -> Vec<&Tile<P>> {
        self.slots
            .get(&Self::slot_key(scope, job))
            .into_iter()
            .flatten()
            .filter_map(|id| self.get(*id))
            .filter(|tile| tile.is_active() && tile.job == job)
            .collect()
    }

    fn tile_index(id: TileId) -> core::result::Result<usize, &'static str> {
        usize::try_from(id.get()).map_err(|_| "tile index out of range")
    }

    /// The first swept tile in a slot that carries exactly this payload.
    fn dead_in_slot_with(&self, job: &str, scope: ScopeId, payload: &P) -> Option<TileId> {
        self.slots
            .get(&Self::slot_key(scope, job))?
            .iter()
            .filter_map(|id| self.get(*id))
            .find(|tile| {
                matches!(tile.status, Status::Dead { .. })
                    && tile.job == job
                    && &tile.payload == payload
            })
            .map(Tile::id)
    }

    fn scope_index_of(id: ScopeId) -> core::result::Result<usize, &'static str> {
        usize::try_from(id.get()).map_err(|_| "scope index out of range")
    }

    /// Checks the tiles an admission cites: each must exist, be active, and
    /// fill the same job and scope as the admission itself. These are the
    /// rules the gate enforces on `supersedes`, restated here so a crafted
    /// log cannot produce a state the public API refuses to produce.
    fn check_citations(
        &self,
        job: &str,
        scope: ScopeId,
        supersedes: &[TileId],
    ) -> core::result::Result<(), &'static str> {
        for cited in supersedes {
            let index = Self::tile_index(*cited)?;
            if index >= self.tiles.len() {
                return Err("unknown tile");
            }
            let tile = &self.tiles[index];
            if !tile.is_active() {
                return Err("cited tile is not active");
            }
            if tile.job != job || tile.scope != scope {
                return Err("cited tile fills a different job or scope");
            }
        }
        Ok(())
    }

    /// Checks that `event` makes sense against the current state.
    ///
    /// Only [`replay`](Self::replay) needs this: events the store builds
    /// itself are valid by construction. The reason strings are short and
    /// stable so a corrupted log can be diagnosed.
    fn check(&self, event: &Event<P>) -> core::result::Result<(), &'static str> {
        match event {
            Event::Params { params } => {
                if params.validate().is_err() {
                    return Err("invalid parameters");
                }
            }
            Event::Scope { name, parent } => {
                let parent = (*parent).ok_or("the root scope has no event")?;
                self.scope_record(parent)
                    .map_err(|_| "unknown parent scope")?;
                if self.scope_index.contains_key(&(Some(parent), name.clone())) {
                    return Err("duplicate scope");
                }
            }
            Event::Agent { name, .. } => {
                if self.agent_index.contains_key(name) {
                    return Err("duplicate agent");
                }
            }
            Event::Admit {
                job,
                scope,
                origin,
                supersedes,
                ..
            } => {
                self.scope_record(*scope).map_err(|_| "unknown scope")?;
                self.agent_name(*origin).map_err(|_| "unknown agent")?;
                self.check_citations(job, *scope, supersedes)?;
            }
            Event::Outcome { tile, .. } => {
                let index = Self::tile_index(*tile)?;
                if index >= self.tiles.len() {
                    return Err("unknown tile");
                }
                if matches!(self.tiles[index].status, Status::Dead { .. }) {
                    return Err("tile is dead");
                }
            }
            Event::Retract { tile } | Event::Pin { tile, .. } => {
                let index = Self::tile_index(*tile)?;
                if index >= self.tiles.len() {
                    return Err("unknown tile");
                }
                if !self.tiles[index].is_active() {
                    return Err("tile is not active");
                }
            }
            Event::Sweep { dead } => {
                for (tile, _) in dead {
                    let index = Self::tile_index(*tile)?;
                    if index >= self.tiles.len() {
                        return Err("unknown tile");
                    }
                    if !self.tiles[index].is_active() {
                        return Err("tile is not active");
                    }
                }
            }
            Event::Adopt { tile, .. } => {
                let index = Self::tile_index(*tile)?;
                if index >= self.tiles.len() {
                    return Err("unknown tile");
                }
                if matches!(self.tiles[index].status, Status::Dead { .. }) {
                    return Err("tile is dead");
                }
            }
            Event::Checkpoint(checkpoint) => checkpoint.check()?,
            Event::Tick => {}
            Event::Fold { scope, tile } => {
                let scope_index = Self::scope_index_of(*scope)?;
                if scope_index >= self.scopes.len() {
                    return Err("unknown scope");
                }
                let index = Self::tile_index(*tile)?;
                if index >= self.tiles.len()
                    || self.tiles[index].kind != (TileKind::FoldedScope { scope: *scope })
                {
                    return Err("tile does not stand for this scope");
                }
            }
            Event::Unfold { scope } => {
                let scope_index = Self::scope_index_of(*scope)?;
                if scope_index >= self.scopes.len()
                    || self.scopes[scope_index].folded_into.is_none()
                {
                    return Err("scope is not folded");
                }
            }
        }
        Ok(())
    }

    /// Applies one event: advances the clock, mutates state, appends to the log.
    ///
    /// The event must already be valid for this state; [`check`](Self::check)
    /// is what establishes that for events from outside the store.
    fn apply(&mut self, event: Event<P>) {
        self.now = self.now.next();
        let at = self.now;
        match &event {
            Event::Params { params } => {
                self.params = params.clone();
                while self.outcomes.len() > params.outcome_window {
                    self.outcomes.pop_front();
                }
            }
            Event::Scope { name, parent } => {
                // `check` rejects a scope event without a parent; the root is implicit.
                if let Some(parent) = *parent {
                    let key = (Some(parent), name.clone());
                    let id = ScopeId::from_raw(self.scopes.len() as u64);
                    self.scopes.push(Scope {
                        name: name.clone(),
                        parent: Some(parent),
                        folded_into: None,
                    });
                    self.scope_index.insert(key, id);
                }
            }
            Event::Agent { name, home } => {
                let id = AgentId::from_raw(self.agents.len() as u64);
                self.agents.push(AgentRecord {
                    name: name.clone(),
                    home: home.clone(),
                });
                self.agent_index.insert(name.clone(), id);
            }
            Event::Admit { .. } => self.insert_tile(&event, at),
            Event::Outcome { tile, success } => self.record(*tile, *success, at),
            Event::Adopt { tile, wins, losses } => {
                let index = usize::try_from(tile.get()).unwrap_or(usize::MAX);
                if let Some(entry) = self.tiles.get_mut(index) {
                    entry.faded = entry.faded.decayed(
                        self.params.retention,
                        at.saturating_duration_since(entry.last_outcome.unwrap_or(entry.born)),
                    );
                    entry.faded = Beta::new(
                        entry.faded.wins() + *wins as f64,
                        entry.faded.losses() + *losses as f64,
                    );
                    entry.wins += wins;
                    entry.losses += losses;
                    entry.last_outcome = Some(at);
                }
            }
            Event::Checkpoint(checkpoint) => self.restore(checkpoint),
            Event::Retract { tile } => {
                let index = usize::try_from(tile.get()).unwrap_or(usize::MAX);
                if let Some(entry) = self.tiles.get_mut(index) {
                    entry.status = Status::Retracted;
                }
            }
            Event::Pin { tile, pinned } => {
                let index = usize::try_from(tile.get()).unwrap_or(usize::MAX);
                if let Some(entry) = self.tiles.get_mut(index) {
                    entry.pinned = *pinned;
                }
            }
            Event::Sweep { dead } => {
                for (tile, cause) in dead {
                    let index = usize::try_from(tile.get()).unwrap_or(usize::MAX);
                    if let Some(entry) = self.tiles.get_mut(index) {
                        entry.status = Status::Dead { cause: *cause };
                    }
                }
            }
            Event::Tick => {}
            Event::Fold { scope, tile } => {
                let index = usize::try_from(scope.get()).unwrap_or(usize::MAX);
                if let Some(entry) = self.scopes.get_mut(index) {
                    entry.folded_into = Some(*tile);
                }
            }
            Event::Unfold { scope } => {
                let index = usize::try_from(scope.get()).unwrap_or(usize::MAX);
                if let Some(entry) = self.scopes.get_mut(index) {
                    entry.folded_into = None;
                }
            }
        }
        self.log.push(event);
    }

    /// The admission arm of [`apply`](Self::apply): supersedes the cited tiles
    /// and appends the new one.
    fn insert_tile(&mut self, event: &Event<P>, at: Tick) {
        let Event::Admit {
            job,
            scope,
            origin,
            payload,
            kind,
            supersedes,
            pinned,
            lineage,
        } = event
        else {
            return;
        };
        let (scope, origin, kind, pinned) = (*scope, *origin, *kind, *pinned);
        let id = TileId::from_raw(self.tiles.len() as u64);
        let lineage = lineage.unwrap_or_else(|| self.local_lineage(id));
        for cited in supersedes {
            let index = usize::try_from(cited.get()).unwrap_or(usize::MAX);
            if let Some(tile) = self.tiles.get_mut(index) {
                tile.status = Status::Superseded { by: id };
            }
        }
        self.slots
            .entry(Self::slot_key(scope, job))
            .or_default()
            .push(id);
        self.tiles.push(Tile {
            id,
            job: String::from(job),
            scope,
            origin,
            kind,
            payload: payload.clone(),
            born: at,
            last_outcome: None,
            wins: 0,
            losses: 0,
            faded: Beta::EMPTY,
            supersedes: supersedes.clone(),
            status: Status::Active,
            pinned,
            lineage,
        });
        self.admissions += 1;
    }

    /// The lineage of a tile discovered here rather than imported.
    fn local_lineage(&self, id: TileId) -> Lineage {
        Lineage::new(split_mix64(
            self.params.node_id ^ id.get().wrapping_mul(0x9E37_79B9_7F4A_7C15),
        ))
    }

    /// The outcome arm of [`apply`](Self::apply): updates the tile and the
    /// recent-outcome window.
    fn record(&mut self, tile: TileId, success: bool, at: Tick) {
        let index = usize::try_from(tile.get()).unwrap_or(usize::MAX);
        if let Some(entry) = self.tiles.get_mut(index) {
            // Evaporate everything deposited so far up to this tick, then
            // deposit the new outcome at full weight.
            entry.faded = entry.faded.decayed(
                self.params.retention,
                at.saturating_duration_since(entry.last_outcome.unwrap_or(entry.born)),
            );
            entry.faded.record(success);
            if success {
                entry.wins += 1;
            } else {
                entry.losses += 1;
            }
            entry.last_outcome = Some(at);
        }
        self.outcomes.push_back(Outcome { tile, success, at });
        while self.outcomes.len() > self.params.outcome_window {
            self.outcomes.pop_front();
        }
    }
}
