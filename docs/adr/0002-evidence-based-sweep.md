# ADR 0002: the sweep removes on evidence, never on quota

**Status:** accepted

## Context

The Python prototype's `MortalitySweep` deletes the bottom 15% of tiles by
win rate every time it runs. A quota always removes something, even from a
store in which every tile is excellent, and it removes tiles that have merely
not been tried.

## Decision

A tile is removed for one of two stated reasons, and for no other:

- `Stale`: its remaining evidence, plus a unit of novelty granted at
  admission, has evaporated below `Params::min_evidence`.
- `Discredited`: the upper bound of its credible interval is below
  `Params::discredit_upper`.

Pinned, superseded, and retracted tiles are never swept. Removed tiles stay
as tombstones.

## Consequences

- Nothing is removed when nothing deserves removal, and an untried tile is
  never removed for being untried: one failure leaves the interval far too
  wide to conclude anything.
- Staleness and discrediting are different failures and are reported
  separately, so an application can tell "forgotten" from "shown wrong".
- Novelty is needed because a new tile has no evidence and would otherwise be
  stale at once. At the default retention an untried tile gets about 69 ticks.
- The audit's proposed 1% evaporation rate is the default, and the
  simulations show it is not special (`docs/RESULTS.md`, experiment 2). The
  default is a starting point, not a recommendation.
