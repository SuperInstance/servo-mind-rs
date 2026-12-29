//! The servo: the part that closes the loop.
//!
//! Recording outcomes is only useful if something reads them back and changes
//! how the store behaves. That is the servo. The theory's image is a motor with
//! an encoder: the encoder does not measure the world, it measures the *gap*
//! between what was commanded and what happened, and the controller corrects
//! for that gap. Here the gap is "how often did the tiles we relied on
//! actually work", and the correction is to the store's own parameters.
//!
//! # Epochs keep the rules consistent
//!
//! The hardest part of training a herding dog is not the dog; it is being
//! consistent. An agent learning from the gate has the same need: if the rules
//! change every few seconds, nothing can be learned from them. So a
//! [`Servo`] only touches the store's parameters at an *epoch boundary*, which
//! is once per [`Servo::cycle`], and only moves each parameter a bounded
//! distance per epoch. Within an epoch the gate and the sweep behave the same
//! way for the same inputs.
//!
//! # The control law
//!
//! The servo reads the recent outcomes and computes a smoothed win rate. Then:
//!
//! * **Healthy** (win rate at or above `win_rate_high`): the corpus is
//!   trustworthy, so evidence is kept longer. `retention` moves toward its
//!   maximum.
//! * **Struggling** (win rate at or below `win_rate_low`): stale knowledge is
//!   probably the problem, so evidence is forgotten faster. `retention` moves
//!   toward its minimum.
//! * **Declining** (win rate fell by more than `trend` since the last epoch):
//!   the world changed. Explore more. `explore_rate` moves toward its maximum.
//! * **Improving** (win rate rose by more than `trend`): the current probes are
//!   working. Explore less. `explore_rate` moves toward its minimum.
//!
//! Everything else leaves the parameters alone.
//!
//! # Example
//!
//! ```
//! use servo_mind::{Candidate, FeedbackProcessor, Params, Servo, Store};
//!
//! let mut store = Store::new(Params::default())?;
//! let root = store.root_scope();
//! let agent = store.agent("worker");
//! let tile = store.admit(Candidate::new("greet", root, agent, "hello"))?.id().ok_or("admitted")?;
//!
//! let mut servo = Servo::new(FeedbackProcessor::default());
//! // A run of failures is the encoder signal: the servo raises forgetting.
//! for _ in 0..40 {
//!     store.record_outcome(tile, false)?;
//! }
//! let before = store.params().retention;
//! let report = servo.cycle(&mut store)?;
//! assert!(store.params().retention < before, "struggling stores forget faster: {report:?}");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use crate::clock::Tick;
use crate::error::Result;
use crate::stats::Beta;
use crate::store::Store;
use crate::sweep::SweepReport;

/// The gap between what was asked for and what happened.
///
/// This is the encoder reading. The store's outcomes are the one-bit version
/// of the same thing; an application with a finer measure can quantify it
/// itself and decide where success ends, using [`Gap::within`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Gap {
    /// What was commanded.
    pub commanded: f64,
    /// What was observed.
    pub observed: f64,
}

impl Gap {
    /// A reading of `observed` against `commanded`.
    #[must_use]
    pub const fn new(commanded: f64, observed: f64) -> Self {
        Self {
            commanded,
            observed,
        }
    }

    /// The signed error: `observed - commanded`.
    #[must_use]
    pub const fn error(self) -> f64 {
        self.observed - self.commanded
    }

    /// The magnitude of the error.
    #[must_use]
    pub fn abs_error(self) -> f64 {
        self.error().abs()
    }

    /// Whether the gap counts as a success: the error is within `tolerance`.
    ///
    /// This is how a numeric gap becomes the boolean
    /// [`Store::record_outcome`] expects.
    #[must_use]
    pub fn within(self, tolerance: f64) -> bool {
        self.abs_error() <= tolerance
    }
}

/// One reading of the store, taken at an epoch boundary.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Snapshot {
    /// How many epochs the servo has completed, starting at 1 for the first.
    pub epoch: u64,
    /// The store's logical clock when the snapshot was taken.
    pub tick: Tick,
    /// How many recent outcomes were read.
    pub outcomes: usize,
    /// The smoothed win rate over the recent outcomes: `0.5` when there are none.
    pub win_rate: f64,
    /// The change in win rate since the previous epoch, if there was one.
    pub trend: Option<f64>,
    /// How many tiles were active.
    pub active: usize,
    /// The retention in force *before* this epoch's adjustments.
    pub retention: f64,
    /// The explore rate in force *before* this epoch's adjustments.
    pub explore_rate: f64,
}

/// A store parameter the servo adjusts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Param {
    /// [`Params::retention`](crate::Params::retention): how fast evidence evaporates.
    Retention,
    /// [`Params::explore_rate`](crate::Params::explore_rate): how often the prober explores at random.
    ExploreRate,
}

/// Why the servo moved a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Reason {
    /// The win rate is high; keep evidence longer.
    Healthy,
    /// The win rate is low; forget faster.
    Struggling,
    /// The win rate is falling; the world changed, so explore more.
    Declining,
    /// The win rate is rising; the current probing works, so explore less.
    Improving,
}

/// One parameter change made at an epoch boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Adjustment {
    /// The parameter that moved.
    pub param: Param,
    /// Its value before.
    pub from: f64,
    /// Its value after.
    pub to: f64,
    /// Why.
    pub reason: Reason,
}

/// The control law: turns a history of outcomes into parameter adjustments.
///
/// The defaults are `win_rate_high = 0.7`, `win_rate_low = 0.4`, a trend
/// threshold of `0.1`, a step of at most `0.1` of the remaining distance and
/// never more than `0.05` absolute, retention kept within `[0.9, 0.999]`, and
/// an explore rate kept within `[0.0, 0.5]`. The bands match the fleet's
/// Python servo, which lowers mortality when the recent win rate exceeds 0.7
/// and raises it below 0.4.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FeedbackProcessor {
    /// Win rates at or above this are healthy.
    pub win_rate_high: f64,
    /// Win rates at or below this are struggling.
    pub win_rate_low: f64,
    /// Win-rate changes larger than this (either way) are a trend.
    pub trend_threshold: f64,
    /// The fraction of the remaining distance to a target covered per epoch.
    pub rate: f64,
    /// The largest absolute change any parameter may make in one epoch.
    pub max_step: f64,
    /// The range retention is kept within: `[low, high]`.
    pub retention_range: [f64; 2],
    /// The range the explore rate is kept within: `[low, high]`.
    pub explore_range: [f64; 2],
    /// Adjustments wait until this many outcomes have been recorded.
    pub min_outcomes: usize,
    epochs: u64,
    history: VecDeque<Snapshot>,
}

impl Default for FeedbackProcessor {
    fn default() -> Self {
        Self {
            win_rate_high: 0.7,
            win_rate_low: 0.4,
            trend_threshold: 0.1,
            rate: 0.1,
            max_step: 0.05,
            retention_range: [0.9, 0.999],
            explore_range: [0.0, 0.5],
            min_outcomes: 20,
            epochs: 0,
            history: VecDeque::new(),
        }
    }
}

impl FeedbackProcessor {
    /// Keeps retention within `range` instead of the default `[0.9, 0.999]`.
    ///
    /// This is the dial a deployment sets first. Retention decides how long
    /// a tile's record stays relevant: a healthy servo moves retention to the
    /// top of the range, and the top of the range is how slow the store is to
    /// re-rank a tile that stopped working. A world that changes every few
    /// hundred outcomes wants a top near `0.99`; a world that changes every
    /// few thousand can afford `0.999`.
    ///
    /// The other public fields can be assigned directly; only these two
    /// ranges get builder methods because they are the ones most deployments
    /// tune.
    #[must_use]
    pub fn with_retention_range(mut self, range: [f64; 2]) -> Self {
        self.retention_range = range;
        self
    }

    /// Keeps the explore rate within `range` instead of the default
    /// `[0.0, 0.5]`.
    ///
    /// The bottom of the range is how little exploration a confident store
    /// falls back to. A store whose world changes without warning wants a
    /// floor above zero, so it never stops trying the tiles it ranks lowest.
    #[must_use]
    pub fn with_explore_range(mut self, range: [f64; 2]) -> Self {
        self.explore_range = range;
        self
    }

    /// Reads the store and computes this epoch's adjustments, without applying
    /// them.
    ///
    /// Calling this advances the processor's history, so call it once per
    /// epoch; [`Servo::cycle`] does that for you.
    #[must_use]
    pub fn process<P>(&mut self, store: &Store<P>) -> (Snapshot, Vec<Adjustment>) {
        let retention = store.params().retention;
        let explore_rate = store.params().explore_rate;
        let mut wins = 0.0_f64;
        let mut losses = 0.0_f64;
        let mut outcomes = 0_usize;
        for outcome in store.recent_outcomes() {
            outcomes += 1;
            if outcome.success {
                wins += 1.0;
            } else {
                losses += 1.0;
            }
        }
        let win_rate = Beta::new(wins, losses).mean();
        let trend = self
            .history
            .back()
            .map(|previous| win_rate - previous.win_rate);
        self.epochs += 1;
        let snapshot = Snapshot {
            epoch: self.epochs,
            tick: store.now(),
            outcomes,
            win_rate,
            trend,
            active: store.active_count(),
            retention,
            explore_rate,
        };
        let mut adjustments = Vec::new();
        if outcomes >= self.min_outcomes {
            let retention_target = if win_rate >= self.win_rate_high {
                Some((self.retention_range[1], Reason::Healthy))
            } else if win_rate <= self.win_rate_low {
                Some((self.retention_range[0], Reason::Struggling))
            } else {
                None
            };
            if let Some((target, reason)) = retention_target {
                let to = step_toward(
                    retention,
                    target,
                    self.rate,
                    self.max_step,
                    self.retention_range,
                );
                push_adjustment(&mut adjustments, Param::Retention, retention, to, reason);
            }
            let explore_target = match trend {
                Some(change) if change <= -self.trend_threshold => {
                    Some((self.explore_range[1], Reason::Declining))
                }
                Some(change) if change >= self.trend_threshold => {
                    Some((self.explore_range[0], Reason::Improving))
                }
                _ => None,
            };
            if let Some((target, reason)) = explore_target {
                let to = step_toward(
                    explore_rate,
                    target,
                    self.rate,
                    self.max_step,
                    self.explore_range,
                );
                push_adjustment(
                    &mut adjustments,
                    Param::ExploreRate,
                    explore_rate,
                    to,
                    reason,
                );
            }
        }
        self.history.push_back(snapshot.clone());
        if self.history.len() > 2 {
            self.history.pop_front();
        }
        (snapshot, adjustments)
    }

    /// The most recent snapshot, if any epoch has been processed.
    #[must_use]
    pub fn last_snapshot(&self) -> Option<&Snapshot> {
        self.history.back()
    }
}

/// The bounded step from `from` toward `target`: a fraction `rate` of the
/// remaining distance, never more than `max_step`, and kept inside `range`.
fn step_toward(from: f64, target: f64, rate: f64, max_step: f64, range: [f64; 2]) -> f64 {
    let step = (rate * (target - from)).clamp(-max_step, max_step);
    (from + step).clamp(range[0], range[1])
}

/// Records the adjustment unless the step was zero.
fn push_adjustment(out: &mut Vec<Adjustment>, param: Param, from: f64, to: f64, reason: Reason) {
    if to.total_cmp(&from).is_ne() {
        out.push(Adjustment {
            param,
            from,
            to,
            reason,
        });
    }
}

/// What one servo cycle did.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CycleReport {
    /// The reading the adjustments were based on.
    pub snapshot: Snapshot,
    /// The adjustments applied, possibly empty.
    pub adjustments: Vec<Adjustment>,
    /// What the sweep after the adjustments removed.
    pub swept: SweepReport,
}

/// Reads outcomes, adjusts the store's parameters, and sweeps, once per epoch.
///
/// See the [module documentation](self). A servo owns its
/// [`FeedbackProcessor`]; create it with [`Servo::new`] and call
/// [`Servo::cycle`] at whatever cadence counts as an epoch for the
/// application (every `n` outcomes, every request batch, every probe round).
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Servo {
    processor: FeedbackProcessor,
    epoch: u64,
}

impl Default for Servo {
    fn default() -> Self {
        Self::new(FeedbackProcessor::default())
    }
}

impl Servo {
    /// A servo using the given control law.
    #[must_use]
    pub const fn new(processor: FeedbackProcessor) -> Self {
        Self {
            processor,
            epoch: 0,
        }
    }

    /// How many cycles have run.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The control law in use.
    #[must_use]
    pub const fn processor(&self) -> &FeedbackProcessor {
        &self.processor
    }

    /// Runs one epoch: read, adjust, apply, sweep.
    ///
    /// The adjustments are applied by [`Store::set_params`], which validates
    /// them, so an epoch can never leave the store with an out-of-range
    /// parameter. The sweep runs *after* the new parameters take effect.
    ///
    /// # Errors
    ///
    /// Returns an error only if the adjusted parameters are out of range, which
    /// the default control law prevents by keeping every parameter inside its
    /// range. A custom [`FeedbackProcessor`] with an invalid range would be
    /// caught here.
    pub fn cycle<P: Clone + PartialEq>(&mut self, store: &mut Store<P>) -> Result<CycleReport> {
        let (snapshot, adjustments) = self.processor.process(store);
        self.epoch += 1;
        if !adjustments.is_empty() {
            let mut params = store.params().clone();
            for adjustment in &adjustments {
                match adjustment.param {
                    Param::Retention => params.retention = adjustment.to,
                    Param::ExploreRate => params.explore_rate = adjustment.to,
                }
            }
            store.set_params(params)?;
        }
        let swept = store.sweep();
        Ok(CycleReport {
            snapshot,
            adjustments,
            swept,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gap_points_from_command_to_observation() {
        let gap = Gap::new(1.0, 0.75);
        assert_eq!(gap.error(), -0.25);
        assert_eq!(gap.abs_error(), 0.25);
        assert!(gap.within(0.25));
        assert!(!gap.within(0.2));
    }

    #[test]
    fn step_is_bounded() {
        assert!((step_toward(0.99, 0.9, 0.1, 0.05, [0.9, 0.999]) - 0.981).abs() < 1e-12);
        assert!((step_toward(0.995, 0.9, 1.0, 0.05, [0.9, 0.999]) - 0.945).abs() < 1e-12);
        assert_eq!(
            step_toward(0.9, 0.8, 1.0, 1.0, [0.9, 0.999]),
            0.9,
            "clamped to the range"
        );
        let mut adjustments = Vec::new();
        push_adjustment(
            &mut adjustments,
            Param::Retention,
            0.99,
            0.99,
            Reason::Healthy,
        );
        assert!(adjustments.is_empty(), "a zero step is not an adjustment");
    }
}
