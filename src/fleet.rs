//! Fleet intelligence: telling convergence apart from copying.
//!
//! The theory's claim is that when several agents independently describe the
//! same thing the same way, the structure they describe is real: "enough
//! shadows from enough angles, and the shape resolves." The word that matters
//! is *independently*. One hundred agents holding copies of one tile have cast
//! one shadow, not a hundred.
//!
//! A majority vote cannot tell the difference. [`Convergence`] can: every
//! observation carries a [`Lineage`], observations that share a lineage are
//! known to be copies, and a subject counts as converged only when enough
//! *distinct* lineages agree.
//!
//! # Example
//!
//! ```
//! use servo_mind::{AgentId, Convergence, Lineage, Subject};
//!
//! let subject = Subject::of("the shelf is at 40 fathoms");
//! let mut fleet = Convergence::new(3, 0.9)?;
//! let copied = Lineage::new(1);
//!
//! // One discovery, photocopied 99 times, is one lineage.
//! for agent in 0..100_u64 {
//!     fleet.observe(subject, AgentId::from_raw(agent), copied, 40);
//! }
//! assert!(!fleet.report(subject).converged);
//!
//! // Two more agents finding it on their own makes three lineages.
//! fleet.observe(subject, AgentId::from_raw(100), Lineage::new(2), 40);
//! fleet.observe(subject, AgentId::from_raw(101), Lineage::new(3), 40);
//! let report = fleet.report(subject);
//! assert!(report.converged);
//! assert_eq!(report.independent, 3);
//!
//! // A vote would have been confident after the first copy.
//! assert_eq!(fleet.vote(subject).map(|(claim, _)| claim), Some(40));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use alloc::{collections::BTreeMap, vec::Vec};

use crate::error::{Error, Result};
use crate::ids::{AgentId, Lineage, Subject};

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
struct Observation {
    origin: AgentId,
    lineage: Lineage,
    claim: u64,
}

/// What the fleet concluded about one subject.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ConvergenceReport {
    /// How many distinct lineages have observed this subject.
    pub independent: usize,
    /// The claim held by the most independent lineages.
    pub leading_claim: Option<u64>,
    /// The share of independent lineages holding the leading claim, `0.0` to `1.0`.
    pub agreement: f64,
    /// Whether `independent` meets the minimum and `agreement` meets the threshold.
    pub converged: bool,
}

/// Counts agreement across independent lineages.
///
/// Create one with [`Convergence::new`], which sets how much agreement counts
/// as convergence: at least `min_independent` distinct lineages, and at least
/// `min_agreement` of them holding the same claim.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Convergence {
    min_independent: usize,
    min_agreement: f64,
    observations: BTreeMap<Subject, Vec<Observation>>,
}

impl Convergence {
    /// A tracker that calls a subject converged once at least `min_independent`
    /// distinct lineages agree, and their share of all lineages is at least
    /// `min_agreement`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidParams`] if `min_independent` is zero or
    /// `min_agreement` is not in `(0, 1]`.
    pub fn new(min_independent: usize, min_agreement: f64) -> Result<Self> {
        if min_independent == 0 {
            return Err(Error::InvalidParams {
                param: "min_independent",
                value: 0.0,
            });
        }
        if !min_agreement.is_finite() || min_agreement <= 0.0 || min_agreement > 1.0 {
            return Err(Error::InvalidParams {
                param: "min_agreement",
                value: min_agreement,
            });
        }
        Ok(Self {
            min_independent,
            min_agreement,
            observations: BTreeMap::new(),
        })
    }

    /// Records that `origin` holds `claim` about `subject`, as a copy of `lineage`.
    ///
    /// An observation with a lineage nobody has used before is an independent
    /// discovery. Reusing a lineage says "I got this from there".
    pub fn observe(&mut self, subject: Subject, origin: AgentId, lineage: Lineage, claim: u64) {
        self.observations
            .entry(subject)
            .or_default()
            .push(Observation {
                origin,
                lineage,
                claim,
            });
    }

    /// How many observations about `subject` have been recorded, copies included.
    #[must_use]
    pub fn observations(&self, subject: Subject) -> usize {
        self.observations.get(&subject).map_or(0, Vec::len)
    }

    /// Evaluates convergence for `subject`.
    ///
    /// For each lineage, the claim its holder observed counts once, whichever
    /// agent holds the copy now. A lineage that has reported more than one
    /// claim counts for the one its *latest* observation reported, because a
    /// lineage that changed its mind is one lineage with a new opinion, not two.
    #[must_use]
    pub fn report(&self, subject: Subject) -> ConvergenceReport {
        let Some(seen) = self.observations.get(&subject) else {
            return ConvergenceReport {
                independent: 0,
                leading_claim: None,
                agreement: 0.0,
                converged: false,
            };
        };
        let mut latest: BTreeMap<Lineage, u64> = BTreeMap::new();
        for observation in seen {
            latest.insert(observation.lineage, observation.claim);
        }
        let independent = latest.len();
        let mut tally: BTreeMap<u64, usize> = BTreeMap::new();
        for claim in latest.values() {
            *tally.entry(*claim).or_default() += 1;
        }
        let Some((leading_claim, votes)) = winner(&tally) else {
            return ConvergenceReport {
                independent: 0,
                leading_claim: None,
                agreement: 0.0,
                converged: false,
            };
        };
        let agreement = votes as f64 / independent as f64;
        ConvergenceReport {
            independent,
            leading_claim: Some(leading_claim),
            agreement,
            converged: independent >= self.min_independent && agreement >= self.min_agreement,
        }
    }

    /// The majority vote over `subject`, counting every observation including
    /// copies. Returns the winning claim and its share, or `None` with no
    /// observations.
    ///
    /// This is the baseline convergence is measured against; it is here so an
    /// application can show both numbers.
    #[must_use]
    pub fn vote(&self, subject: Subject) -> Option<(u64, f64)> {
        let seen = self.observations.get(&subject)?;
        let mut tally: BTreeMap<u64, usize> = BTreeMap::new();
        for observation in seen {
            *tally.entry(observation.claim).or_default() += 1;
        }
        let total = seen.len();
        let (claim, votes) = winner(&tally)?;
        Some((claim, votes as f64 / total as f64))
    }
}

/// The claim with the most votes; on a tie, the smallest claim, so the result
/// does not depend on iteration order.
fn winner(tally: &BTreeMap<u64, usize>) -> Option<(u64, usize)> {
    tally
        .iter()
        .map(|(&claim, &votes)| (claim, votes))
        .min_by_key(|&(claim, votes)| (usize::MAX - votes, claim))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameters_are_validated() {
        assert!(Convergence::new(0, 0.9).is_err());
        assert!(Convergence::new(2, 0.0).is_err());
        assert!(Convergence::new(2, 1.0).is_ok());
    }

    #[test]
    fn a_lineage_that_changes_its_mind_counts_once_for_its_latest_claim() {
        let subject = Subject::of("x");
        let mut fleet = Convergence::new(1, 1.0).unwrap();
        let lineage = Lineage::new(5);
        fleet.observe(subject, AgentId::from_raw(0), lineage, 1);
        fleet.observe(subject, AgentId::from_raw(1), lineage, 2);
        let report = fleet.report(subject);
        assert_eq!(report.independent, 1);
        assert_eq!(report.leading_claim, Some(2));
        assert!((report.agreement - 1.0).abs() < 1e-12);
    }

    #[test]
    fn empty_subject_is_not_converged() {
        let fleet = Convergence::new(1, 0.5).unwrap();
        let report = fleet.report(Subject::of("nothing"));
        assert!(!report.converged);
        assert_eq!(report.independent, 0);
        assert_eq!(fleet.vote(Subject::of("nothing")), None);
    }
}
