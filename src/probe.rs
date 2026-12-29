//! Active probing: deciding what to test next.
//!
//! A store that only waits for outcomes learns slowly and learns unevenly: the
//! tiles that happen to get used get refined, and the ones nobody touches stay
//! vague. The theory's answer is *sonar*. A bat cannot see in the dark, so it
//! emits a sound and listens to what comes back. The system does the same: it
//! emits a probe at a place where its knowledge is thin, and records the echo
//! as outcomes and new tiles.
//!
//! Four kinds of blind spot are found by [`Store::blind_spots`]:
//!
//! * [`ProbeTarget::Boundary`] — a tile whose credible interval is wide. Its
//!   success rate is not pinned down; more uses would narrow it.
//! * [`ProbeTarget::Coverage`] — a scope with no active tiles in it. Nobody has
//!   looked here at all.
//! * [`ProbeTarget::Consistency`] — a job in a scope with two or more active
//!   tiles that the evidence has not yet separated. Something is contested.
//! * [`ProbeTarget::Uncontested`] — a job in a scope with exactly one active
//!   tile. Nothing has been proposed as an alternative, so when this tile
//!   stops working there is nothing to fall back on. The store cannot invent
//!   an alternative; an application answers this probe by admitting one, for
//!   example by re-admitting a tile the sweep removed.
//!
//! Which blind spot to probe is a matter of *desire*: the theory's word for
//! what the system is hungry for. A [`Desire`] scores each blind spot; the
//! [`Prober`] picks the highest score, except that with probability
//! `explore_rate` it picks one at random instead. The random share matters: a
//! fleet of agents that all probe the hungriest spot probe the same spot.
//!
//! # Example
//!
//! ```
//! use servo_mind::{Candidate, Hunger, Params, ProbeTarget, Prober, Store};
//!
//! let mut store = Store::new(Params { explore_rate: 0.0, ..Params::default() })?;
//! let root = store.root_scope();
//! let agent = store.agent("scout");
//! let quiet = store.scope("quiet-room", root)?;
//!
//! // A claim nobody has tried, and a room nobody has written in: two blind spots.
//! store.admit(Candidate::new("greet", root, agent, "hello"))?;
//!
//! // With no exploration, the hungriest blind spot is chosen: the untried tile
//! // scores 0.5 x 1.0, the empty room 0.3 x 1.0.
//! let mut prober = Prober::seed(1);
//! let tile = store.best("greet", root).ok_or("admitted")?.id();
//! let probe = prober.next(&store, &Hunger::default()).ok_or("there are blind spots")?;
//! assert_eq!(probe.target, ProbeTarget::Boundary(tile));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use alloc::{string::String, vec::Vec};

use crate::ids::{ScopeId, TileId};
use crate::rng::Rng;
use crate::store::Store;
use crate::tile::TileKind;

/// Where a probe is aimed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ProbeTarget {
    /// Test this tile again: its success rate is not yet pinned down.
    Boundary(TileId),
    /// Look inside this scope: it has no active tiles of its own.
    Coverage(ScopeId),
    /// Settle a contested job: several active tiles in one scope fill it.
    Consistency {
        /// The contested job.
        job: String,
        /// The scope it is contested in.
        scope: ScopeId,
    },
    /// Offer an alternative for a job that has only one way of being done.
    Uncontested {
        /// The job with a single active tile.
        job: String,
        /// The scope it is uncontested in.
        scope: ScopeId,
    },
}

/// A place where the store's knowledge is weak.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BlindSpot {
    /// Where to probe.
    pub target: ProbeTarget,
    /// How little is known, from `0.0` (nothing to learn) to `1.0` (nothing known).
    pub uncertainty: f64,
}

/// What a system is hungry for: scores blind spots so the hungriest is probed first.
///
/// The theory's claim is that the *desire* is the design: state what you want
/// precisely enough and the behaviour falls out of it. Here the desire is a
/// scoring function. Return higher numbers for blind spots that would relieve
/// more hunger. [`Hunger`] is the built-in desire; an application can supply
/// its own, for example one that prefers blind spots in the scope a user is
/// working in.
pub trait Desire<P> {
    /// Scores one blind spot, given the store it was found in.
    fn hunger(&self, spot: &BlindSpot, store: &Store<P>) -> f64;
}

/// The built-in desire: be less wrong about everything, weighted by kind.
///
/// Each blind spot's score is its uncertainty times the weight for its kind.
/// The default weights are `0.5` for boundaries, `0.3` for coverage, `0.2`
/// for consistency, and `0.4` for uncontested jobs. The first three mirror the
/// fleet's Python sonar, which spends half its effort refining, some exploring,
/// and a little verifying; the Python sonar does not track uncontested jobs,
/// and this crate does, because a job with no alternative is the blind spot
/// that hurts most when the world changes.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Hunger {
    /// Weight for [`ProbeTarget::Boundary`].
    pub boundary: f64,
    /// Weight for [`ProbeTarget::Coverage`].
    pub coverage: f64,
    /// Weight for [`ProbeTarget::Consistency`].
    pub consistency: f64,
    /// Weight for [`ProbeTarget::Uncontested`].
    pub uncontested: f64,
}

impl Default for Hunger {
    fn default() -> Self {
        Self {
            boundary: 0.5,
            coverage: 0.3,
            consistency: 0.2,
            uncontested: 0.4,
        }
    }
}

impl<P> Desire<P> for Hunger {
    fn hunger(&self, spot: &BlindSpot, _store: &Store<P>) -> f64 {
        let weight = match spot.target {
            ProbeTarget::Boundary(_) => self.boundary,
            ProbeTarget::Coverage(_) => self.coverage,
            ProbeTarget::Consistency { .. } => self.consistency,
            ProbeTarget::Uncontested { .. } => self.uncontested,
        };
        weight * spot.uncertainty
    }
}

/// A probe the prober has chosen.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Probe {
    /// Where to aim.
    pub target: ProbeTarget,
    /// The desire's score for this target; `0.0` for a random exploration.
    pub score: f64,
}

/// Chooses the next probe from a store's blind spots.
///
/// Exploration is seeded, so two probers with the same seed choose the same
/// probes in the same situations. See [`Rng`] for the generator.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Prober {
    rng: Rng,
}

impl Default for Prober {
    fn default() -> Self {
        Self::seed(0)
    }
}

impl Prober {
    /// A prober that explores using randomness derived from `seed`.
    #[must_use]
    pub fn seed(seed: u64) -> Self {
        Self {
            rng: Rng::seed(seed ^ 0xA5A5_A5A5_A5A5_A5A5),
        }
    }

    /// Chooses the next probe.
    ///
    /// With probability [`explore_rate`](crate::Params::explore_rate) the
    /// choice is uniformly random among the blind spots; otherwise it is the
    /// blind spot with the highest score under `desire`. Ties go to the blind
    /// spot listed first, so the choice is deterministic for a given state and
    /// seed. Returns `None` when the store has no blind spots.
    pub fn next<P>(&mut self, store: &Store<P>, desire: &dyn Desire<P>) -> Option<Probe> {
        let spots = store.blind_spots();
        if spots.is_empty() {
            return None;
        }
        if self.rng.next_f64() < store.params().explore_rate {
            let index = self.rng.next_index(spots.len())?;
            let spot = &spots[index];
            return Some(Probe {
                target: spot.target.clone(),
                score: 0.0,
            });
        }
        // Ties keep the earlier blind spot, so the choice does not depend on
        // iteration order.
        let mut best: Option<(&BlindSpot, f64)> = None;
        for spot in &spots {
            let value = desire.hunger(spot, store);
            if best.is_none_or(|(_, best_score)| value > best_score) {
                best = Some((spot, value));
            }
        }
        best.map(|(spot, score)| Probe {
            target: spot.target.clone(),
            score,
        })
    }
}

impl<P> Store<P> {
    /// Lists where the store's knowledge is weak.
    ///
    /// Blind spots are listed in a deterministic order: active tiles by
    /// identifier, then scopes by identifier, then contested jobs by scope
    /// and name, then uncontested jobs by scope and name. The list is
    /// recomputed on every call and costs time linear in the number of
    /// active tiles plus scopes.
    #[must_use]
    pub fn blind_spots(&self) -> Vec<BlindSpot> {
        let retention = self.params().retention;
        let confidence = self.params().confidence;
        let now = self.now();
        let mut spots = Vec::new();

        for tile in self.active() {
            if tile.kind != TileKind::Claim {
                continue;
            }
            let interval = tile.evidence(retention, now).interval(confidence);
            spots.push(BlindSpot {
                target: ProbeTarget::Boundary(tile.id()),
                uncertainty: interval.width(),
            });
        }

        let mut occupied: Vec<bool> = alloc::vec![false; self.scopes.len()];
        for tile in self.active() {
            let flag = usize::try_from(tile.scope().get())
                .ok()
                .and_then(|index| occupied.get_mut(index));
            if let Some(flag) = flag {
                *flag = true;
            }
        }
        for (index, flag) in occupied.iter().enumerate() {
            if index > 0 && !flag {
                spots.push(BlindSpot {
                    target: ProbeTarget::Coverage(ScopeId::from_raw(index as u64)),
                    uncertainty: 1.0,
                });
            }
        }

        // Group active tiles by (scope, job) using the slot index.
        for ((scope, _), members) in &self.slots {
            let Some(first) = members
                .iter()
                .find_map(|id| self.get(*id))
                .filter(|tile| tile.is_active())
            else {
                continue;
            };
            let job = first.job.clone();
            let mut strengths: Vec<f64> = members
                .iter()
                .filter_map(|id| self.get(*id))
                .filter(|tile| tile.is_active() && tile.job == job && tile.kind == TileKind::Claim)
                .map(|tile| tile.evidence(retention, now).mean())
                .collect();
            if strengths.len() < 2 {
                if strengths.len() == 1 && first.kind == TileKind::Claim {
                    spots.push(BlindSpot {
                        target: ProbeTarget::Uncontested { job, scope: *scope },
                        uncertainty: 1.0,
                    });
                }
                continue;
            }
            strengths.sort_by(f64::total_cmp);
            let top = strengths[strengths.len() - 1];
            let second = strengths[strengths.len() - 2];
            let separation = (top - second).clamp(0.0, 1.0);
            spots.push(BlindSpot {
                target: ProbeTarget::Consistency { job, scope: *scope },
                uncertainty: 0.5 + 0.5 * (1.0 - separation),
            });
        }
        spots
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hunger_weights_each_kind() {
        let desire = Hunger {
            boundary: 1.0,
            coverage: 0.5,
            consistency: 0.25,
            uncontested: 0.75,
        };
        let boundary = BlindSpot {
            target: ProbeTarget::Boundary(TileId::from_raw(0)),
            uncertainty: 0.8,
        };
        let coverage = BlindSpot {
            target: ProbeTarget::Coverage(ScopeId::from_raw(1)),
            uncertainty: 0.8,
        };
        let consistency = BlindSpot {
            target: ProbeTarget::Consistency {
                job: String::from("j"),
                scope: ScopeId::from_raw(1),
            },
            uncertainty: 0.8,
        };
        let store = Store::<u8>::new(crate::Params::default()).unwrap();
        assert_eq!(desire.hunger(&boundary, &store), 0.8);
        assert_eq!(desire.hunger(&coverage, &store), 0.4);
        assert_eq!(desire.hunger(&consistency, &store), 0.2);
    }
}
