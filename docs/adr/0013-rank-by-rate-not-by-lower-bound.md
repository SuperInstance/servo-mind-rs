# ADR 0013: tiles are ranked by evaporated rate, not by a lower bound

**Status:** accepted

## Context

Ranked by success rate, a tile with four wins from four uses goes ahead of a
tile with 180 wins from 200 losses. The model router lost seven points
before a simulated outage to lucky starts. Ranking by the lower bound of
each tile's credible interval prevents that, and was tried.

## Decision

Keep ranking by the evaporated success rate, with a neutral `0.5` for a tile
with no evidence. `Tile::lower_bound` is public for applications that want
the conservative order.

## Consequences

- The lower bound was reverted because it is harsh on small samples in the
  other direction: one failure drives a new tile's bound near zero, and
  nothing but exploration brings it back. On the simulation worlds an agent
  that explored little kept a mediocre tile for the whole run, because every
  untried alternative ranked below it. That cost more than lucky starts did.
- The damage from a lucky start is bounded by evaporation: a streak fades
  like any other evidence. The simulations and the router example report
  the cost rather than hide it.
- An application that prefers lower bounds must explore enough to re-try
  tiles that failed early, and the documentation says so.
