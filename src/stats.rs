//! Evidence: how much a tile has been tried, and how much of that is still
//! worth listening to.
//!
//! A tile's record is two counts, wins and losses. Three things are done with
//! them:
//!
//! * **Scoring.** [`Beta::mean`] is the success rate with one assumed win and
//!   one assumed loss mixed in, so a tile that worked once does not look better
//!   than a tile that worked ninety times out of a hundred.
//! * **Bounding.** [`Beta::interval`] gives a range that the true success rate
//!   probably lies in. A tile is only as trusted as its *lower* bound, and only
//!   written off when its *upper* bound is low.
//! * **Evaporation.** [`Beta::decayed`] shrinks old evidence geometrically.
//!   Evidence that is never refreshed fades toward "no evidence", which is the
//!   pheromone trail nobody walked down this week.
//!
//! The maths is deliberately closed-form (a Wilson score interval with
//! tabulated z-scores) so that it runs in `no_std` with no dependencies and
//! gives bit-identical answers on every platform.

use core::fmt;

/// How sure a credible interval claims to be.
///
/// The bounds use fixed z-scores for three standard levels. Keeping the set
/// small keeps the arithmetic exact and dependency-free.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Confidence {
    /// 90%: a looser range, useful when evidence is scarce.
    P90,
    /// 95%: the default.
    #[default]
    P95,
    /// 99%: a wider range; demands more evidence before trusting or writing off a tile.
    P99,
}

impl Confidence {
    /// The two-sided z-score for this level.
    #[must_use]
    pub const fn z(self) -> f64 {
        match self {
            Self::P90 => 1.644_853_626_951_472_2,
            Self::P95 => 1.959_963_984_540_054,
            Self::P99 => 2.575_829_303_548_900_4,
        }
    }
}

impl fmt::Display for Confidence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::P90 => "90%",
            Self::P95 => "95%",
            Self::P99 => "99%",
        })
    }
}

/// A range of plausible success rates, each in `[0, 1]`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Interval {
    /// The pessimistic end: the success rate is probably at least this.
    pub lower: f64,
    /// The optimistic end: the success rate is probably at most this.
    pub upper: f64,
}

impl Interval {
    /// The width of the range: how little we know.
    #[must_use]
    pub fn width(self) -> f64 {
        self.upper - self.lower
    }
}

/// A record of wins and losses, treated as evidence about a success rate.
///
/// Counts may be fractional because evaporation scales them.
///
/// # Example
///
/// ```
/// use servo_mind::{Beta, Confidence};
///
/// let lucky = Beta::new(1.0, 0.0); // worked the one time it was tried
/// let steady = Beta::new(90.0, 10.0);
///
/// assert!(lucky.mean() < steady.mean()); // one win does not outrank ninety
/// assert!(lucky.interval(Confidence::P95).width() > steady.interval(Confidence::P95).width());
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Beta {
    wins: f64,
    losses: f64,
}

impl Beta {
    /// No evidence at all.
    pub const EMPTY: Self = Self {
        wins: 0.0,
        losses: 0.0,
    };

    /// Builds a record, clamping anything that is not a finite non-negative
    /// count to zero.
    #[must_use]
    pub fn new(wins: f64, losses: f64) -> Self {
        Self {
            wins: sanitize(wins),
            losses: sanitize(losses),
        }
    }

    /// The number of wins (possibly scaled by evaporation).
    #[must_use]
    pub const fn wins(self) -> f64 {
        self.wins
    }

    /// The number of losses (possibly scaled by evaporation).
    #[must_use]
    pub const fn losses(self) -> f64 {
        self.losses
    }

    /// Total evidence.
    #[must_use]
    pub fn total(self) -> f64 {
        self.wins + self.losses
    }

    /// Records one outcome.
    pub fn record(&mut self, success: bool) {
        if success {
            self.wins += 1.0;
        } else {
            self.losses += 1.0;
        }
    }

    /// The success rate with one assumed win and one assumed loss mixed in.
    ///
    /// With no evidence this is `0.5`; with a lot of evidence it approaches the
    /// raw rate. The prior is what makes a single lucky win unconvincing.
    #[must_use]
    pub fn mean(self) -> f64 {
        (1.0 + self.wins) / (2.0 + self.total())
    }

    /// A credible interval for the success rate at the given confidence.
    ///
    /// This is the Wilson score interval computed on the counts as given. It
    /// never divides by zero: with no evidence the interval is `[0, 1]`.
    #[must_use]
    pub fn interval(self, confidence: Confidence) -> Interval {
        let total = self.total();
        if total <= 0.0 {
            return Interval {
                lower: 0.0,
                upper: 1.0,
            };
        }
        let z = confidence.z();
        let share = self.wins / total;
        let z_squared = z * z;
        let denominator = 1.0 + z_squared / total;
        let centre = share + z_squared / (2.0 * total);
        let spread = z * sqrt(share * (1.0 - share) / total + z_squared / (4.0 * total * total));
        Interval {
            lower: ((centre - spread) / denominator).clamp(0.0, 1.0),
            upper: ((centre + spread) / denominator).clamp(0.0, 1.0),
        }
    }

    /// The evidence that remains after `elapsed` ticks of evaporation.
    ///
    /// `retention` is the fraction of evidence that survives one tick: `1.0`
    /// never forgets, `0.99` forgets one percent per tick. Both wins and losses
    /// fade at the same rate, so the *rate* stays put while the *confidence*
    /// in it drains away toward "no evidence".
    #[must_use]
    pub fn decayed(self, retention: f64, elapsed: u64) -> Self {
        let factor = pow(retention, elapsed);
        Self {
            wins: self.wins * factor,
            losses: self.losses * factor,
        }
    }
}

/// The fraction of a tile's evidence that is still present after `elapsed`
/// ticks at the given per-tick `retention`.
#[must_use]
pub fn pow(base: f64, exponent: u64) -> f64 {
    if !(0.0..=1.0).contains(&base) {
        // Callers validate parameters; this keeps the function total anyway.
        return 1.0;
    }
    // Exponentiation by squaring. `f64::powi` would cap the exponent at i32.
    let mut result = 1.0;
    let mut factor = base;
    let mut remaining = exponent;
    while remaining > 0 {
        if remaining & 1 == 1 {
            result *= factor;
        }
        remaining >>= 1;
        if remaining > 0 {
            factor *= factor;
        }
    }
    result
}

/// Square root by Newton's method.
///
/// `core` has no `f64::sqrt` (it needs a math library), and the crate keeps
/// its zero-dependency promise by doing it itself. The first estimate halves
/// the exponent; six Newton steps from there are accurate to within one unit in
/// the last place, which is far tighter than a credible interval needs.
#[must_use]
pub fn sqrt(value: f64) -> f64 {
    if value.is_nan() || value <= 0.0 {
        // Zero, negative zero, negatives (NaN), and NaN itself all map here.
        return if value == 0.0 {
            value
        } else if value < 0.0 {
            f64::NAN
        } else {
            value
        };
    }
    if value.is_infinite() {
        return value;
    }
    // Halve the exponent of the bit pattern for a first estimate.
    let mut estimate = f64::from_bits((value.to_bits() >> 1) + (0x1FF8_u64 << 48));
    for _ in 0..6 {
        estimate = estimate.midpoint(value / estimate);
    }
    estimate
}

const fn sanitize(value: f64) -> f64 {
    if value.is_finite() && value >= 0.0 {
        value
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn empty_evidence_is_uninformative() {
        let empty = Beta::EMPTY;
        assert_eq!(empty.mean(), 0.5);
        let interval = empty.interval(Confidence::P95);
        assert_eq!(
            interval,
            Interval {
                lower: 0.0,
                upper: 1.0
            }
        );
    }

    #[test]
    fn interval_matches_reference_values() {
        let lucky = Beta::new(1.0, 0.0).interval(Confidence::P95);
        assert!(close(lucky.lower, 0.206_549), "{lucky:?}");
        let steady = Beta::new(90.0, 10.0).interval(Confidence::P95);
        assert!(close(steady.lower, 0.825_634), "{steady:?}");
        let failed = Beta::new(0.0, 6.0).interval(Confidence::P95);
        assert!(close(failed.upper, 0.390_334), "{failed:?}");
    }

    #[test]
    fn one_win_never_outranks_ninety() {
        assert!(
            Beta::new(1.0, 0.0).interval(Confidence::P95).lower
                < Beta::new(90.0, 10.0).interval(Confidence::P95).lower
        );
        assert!(
            Beta::new(1.0, 0.0).interval(Confidence::P99).lower
                < Beta::new(90.0, 10.0).interval(Confidence::P99).lower
        );
    }

    #[test]
    fn more_evidence_narrows_the_interval() {
        let narrow = Beta::new(9.0, 1.0).interval(Confidence::P95).width();
        let wide = Beta::new(90.0, 10.0).interval(Confidence::P95).width();
        assert!(wide < narrow);
    }

    #[test]
    fn higher_confidence_widens_the_interval() {
        let beta = Beta::new(5.0, 5.0);
        assert!(beta.interval(Confidence::P90).width() < beta.interval(Confidence::P95).width());
        assert!(beta.interval(Confidence::P95).width() < beta.interval(Confidence::P99).width());
    }

    #[test]
    fn decay_is_monotone_and_preserves_the_rate() {
        let beta = Beta::new(80.0, 20.0);
        let mut previous = beta;
        for elapsed in 1..200_u64 {
            let decayed = beta.decayed(0.99, elapsed);
            assert!(decayed.total() < previous.total());
            // Evaporation drains confidence, not the observed rate.
            assert!(close(decayed.wins() / decayed.total(), 0.8));
            assert!(decayed.mean() <= beta.mean());
            previous = decayed;
        }
        assert!(close(beta.decayed(1.0, 1_000).total(), beta.total()));
    }

    #[test]
    fn pow_agrees_with_repeated_multiplication() {
        let mut repeated = 1.0;
        for exponent in 1..40_u64 {
            repeated *= 0.97;
            assert!(close(pow(0.97, exponent), repeated));
        }
        assert_eq!(pow(0.5, 0), 1.0);
    }

    #[test]
    fn sqrt_agrees_with_known_values() {
        assert_eq!(sqrt(4.0), 2.0);
        assert!((sqrt(2.0) * sqrt(2.0) - 2.0).abs() < 1e-15);
        assert!((sqrt(1.0e300) - 1.0e150).abs() / 1.0e150 < 1e-14);
        assert!((sqrt(1.0e-300) - 1.0e-150).abs() / 1.0e-150 < 1e-14);
        assert_eq!(sqrt(0.0), 0.0);
        assert!(sqrt(-1.0).is_nan());
        assert_eq!(sqrt(f64::INFINITY), f64::INFINITY);
        assert!((sqrt(f64::MAX)).is_finite());
        for value in [2.0, 3.0, 10.0, 123.456, 7.0e-9] {
            let root = sqrt(value);
            assert!(
                (root * root - value).abs() <= 4.0 * f64::EPSILON * value,
                "{value}"
            );
        }
    }

    #[test]
    fn non_finite_counts_are_dropped() {
        let beta = Beta::new(f64::NAN, -3.0);
        assert_eq!(beta, Beta::EMPTY);
    }
}
