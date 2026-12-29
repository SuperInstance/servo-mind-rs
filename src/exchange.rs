//! Tile exchange: moving knowledge between stores.
//!
//! The theory's name for this is the I2I protocol, and its image is a virus: a
//! small packet that enters a cell and is executed by the cell's own
//! machinery. An agent's version is a **tile bundle**: one tile's job, room,
//! content, origin, and record, small enough to send anywhere.
//!
//! Exchanging tiles is how a fleet learns as a fleet. One agent finds a
//! better way to do a job; it exports the tile; every agent that imports it
//! starts with the finder's evidence instead of from nothing.
//!
//! # What the importer does with a bundle
//!
//! [`Store::import`] does not trust the bundle, but it does not ignore it
//! either. It hands the bundle to the same gate every candidate goes
//! through first, and only a bundle the gate admits changes anything: then,
//! and only then, the bundle's scope path is resolved (creating rooms it
//! has never heard of) and the foreign agent is registered under a name
//! that includes the exporting store's `node_id`. A bundle the gate turns
//! away changes nothing at all: no room, no agent, no event.
//!
//! * **Vacancy, seed, or rediscovery:** the tile is admitted, and the
//!   bundle's win and loss counts are added to it as fresh evidence. The result is
//!   [`ImportOutcome::Adopted`].
//! * **Restatement:** an active tile here already says exactly this. Nothing
//!   changes. The result is [`ImportOutcome::Restated`]. A bundle's record
//!   is only adopted when it fills a vacancy; it is never added to a tile
//!   this store already has, because a copy is not evidence. Another
//!   store's wins were earned in another store's world, and a tile that is
//!   failing here must not be kept afloat by succeeding there.
//! * **Anything else:** the gate's rejection, unchanged, as
//!   [`ImportOutcome::Rejected`]. A foreign tile does not get to displace a
//!   local competitor without naming it.
//!
//! Imported evidence does not enter the servo's window. The servo adapts to
//! what *this* store observed; other stores' outcomes are evidence about a
//! tile, not about this store's parameters.
//!
//! # Copies keep their lineage
//!
//! A bundle carries the tile's [`Lineage`]. An imported tile keeps it, and so
//! does a copy of a copy. That is what lets [`Convergence`](crate::Convergence) tell a thousand
//! agents who all received one tile from one agent who found it. Give every
//! store in a fleet a different [`Params::node_id`](crate::Params::node_id) or the lineages two
//! stores derive for their own discoveries will collide.
//!
//! # Example
//!
//! ```
//! use servo_mind::{Candidate, ImportOutcome, Params, Store};
//!
//! let mut scout = Store::new(Params { node_id: 1, ..Params::default() })?;
//! let mut worker = Store::new(Params { node_id: 2, ..Params::default() })?;
//!
//! let kitchen = scout.scope("kitchen", scout.root_scope())?;
//! let finder = scout.agent("finder");
//! let tile = scout.admit(Candidate::new("fire-extinguisher", kitchen, finder, "powder"))?
//!     .id()
//!     .ok_or("admitted")?;
//! for _ in 0..20 {
//!     scout.record_outcome(tile, true)?;
//! }
//!
//! // The worker has never heard of the kitchen, let alone the powder.
//! let bundle = scout.export(tile)?;
//! match worker.import(bundle)? {
//!     ImportOutcome::Adopted { id, .. } => {
//!         let adopted = worker.get(id).ok_or("adopted")?;
//!         assert_eq!(adopted.wins(), 20, "the finder's record came along");
//!         assert_eq!(worker.scope_path(adopted.scope())?, ["kitchen"]);
//!     }
//!     other => panic!("expected a vacancy: {other:?}"),
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use alloc::{string::String, vec::Vec};

use crate::error::Result;
use crate::gate::{Admission, Path, Rejection};
use crate::ids::Lineage;
use crate::store::{Home, Store};
use crate::tile::Candidate;

/// One tile prepared for transport: everything another store needs to give it
/// a home.
///
/// Produced by [`Store::export`] and consumed by [`Store::import`]. With the
/// `serde` feature it can be serialized and sent over any channel.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TileBundle<P> {
    /// The job the tile does.
    pub job: String,
    /// The tile's room, as names from the root down. Empty means the root.
    pub scope: Vec<String>,
    /// The tile's content.
    pub payload: P,
    /// The name of the agent that produced the tile, in its home store.
    pub origin: String,
    /// The home store's `node_id`, kept so the agent can be registered here
    /// under a name no local agent can collide with.
    pub node: u64,
    /// Where the knowledge came from. Carried through every copy.
    pub lineage: Lineage,
    /// The tile's wins in its home store. These are the raw counts, which
    /// never fade; the exporting tile's *evaporated* evidence is not
    /// carried, so an imported tile starts with more evidence than the tile
    /// it came from.
    pub wins: u64,
    /// The tile's losses in its home store. The raw count, which never
    /// fades. See [`wins`](Self::wins).
    pub losses: u64,
    /// Whether the tile was protected from the sweep.
    pub pinned: bool,
}

/// What an import did.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ImportOutcome {
    /// The tile was new here and is now active.
    Adopted {
        /// The new tile.
        id: crate::ids::TileId,
        /// Which gate route admitted it.
        path: Path,
    },
    /// An active tile already said exactly this, so nothing changed.
    ///
    /// The local tile keeps its own record. This store's evidence about
    /// this store's world is what ranks the tile.
    Restated {
        /// The existing tile.
        id: crate::ids::TileId,
    },
    /// The gate turned the bundle away.
    Rejected(Rejection),
}

impl ImportOutcome {
    /// The tile the bundle affected, whether new or existing.
    #[must_use]
    pub const fn tile(&self) -> Option<crate::ids::TileId> {
        match self {
            Self::Adopted { id, .. } | Self::Restated { id } => Some(*id),
            Self::Rejected(_) => None,
        }
    }

    /// The gate's reason for refusing the bundle, if it did.
    #[must_use]
    pub const fn rejection(&self) -> Option<&Rejection> {
        match self {
            Self::Rejected(reason) => Some(reason),
            _ => None,
        }
    }
}

impl<P: Clone + PartialEq> Store<P> {
    /// Prepares a tile for transport.
    ///
    /// The bundle carries the tile's current record, so export it when the
    /// record is worth carrying. Exporting a tile that is not active is
    /// allowed: a superseded tile's knowledge may be exactly what another
    /// store is missing.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownTile`](crate::Error::UnknownTile) if the
    /// identifier was never issued.
    pub fn export(&self, tile: crate::ids::TileId) -> Result<TileBundle<P>> {
        let tile = self
            .get(tile)
            .ok_or(crate::Error::UnknownTile { id: tile })?;
        let scope = self.scope_path(tile.scope())?;
        let home = self.home_of(tile.origin())?;
        Ok(TileBundle {
            job: String::from(tile.job()),
            scope,
            payload: tile.payload().clone(),
            origin: home.origin,
            node: home.node,
            lineage: tile.lineage(),
            wins: tile.wins(),
            losses: tile.losses(),
            pinned: tile.pinned(),
        })
    }

    /// Offers a bundle from another store to the gate, and adds its record
    /// to whichever tile the gate settles on.
    ///
    /// See the [module documentation](self) for the three outcomes. A
    /// bundle the gate admits creates any scope on its path that does not
    /// exist yet and registers the foreign agent as `"<origin>@<node>"`. A
    /// bundle the gate turns away changes nothing: the store, its scopes,
    /// its agents, and its log are exactly as they were.
    ///
    /// # Errors
    ///
    /// Returns an error only if the bundle's scope path cannot be resolved,
    /// which the path scheme rules out for any bundle this crate produced.
    pub fn import(&mut self, bundle: TileBundle<P>) -> Result<ImportOutcome> {
        // Ask the gate before changing anything: a bundle the gate turns
        // away must leave no trace in the store or in its log.
        let scope = self.existing_scope_path(&bundle.scope);
        let verdict = self.verdict(&bundle.job, scope, &bundle.payload, &[]);
        match verdict {
            Admission::Rejected(Rejection::Restatement { existing }) => {
                Ok(ImportOutcome::Restated { id: existing })
            }
            Admission::Rejected(reason) => Ok(ImportOutcome::Rejected(reason)),
            Admission::Admitted { .. } => {
                // Only now is anything created: the rooms the bundle names,
                // and the agent it came from.
                let scope = self.scope_from_path(&bundle.scope)?;
                let agent = self.foreign_agent(Home {
                    origin: bundle.origin,
                    node: bundle.node,
                });
                let mut candidate = Candidate::new(bundle.job, scope, agent, bundle.payload);
                if bundle.pinned {
                    candidate = candidate.pin();
                }
                match self.admit_with_lineage(candidate, Some(bundle.lineage))? {
                    Admission::Admitted { id, path } => {
                        self.adopt(id, bundle.wins, bundle.losses);
                        Ok(ImportOutcome::Adopted { id, path })
                    }
                    Admission::Rejected(Rejection::Restatement { existing }) => {
                        Ok(ImportOutcome::Restated { id: existing })
                    }
                    Admission::Rejected(reason) => Ok(ImportOutcome::Rejected(reason)),
                }
            }
        }
    }
}
