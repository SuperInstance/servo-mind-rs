# ADR 0012: a bundle's record is adopted only into a vacancy

**Status:** accepted

## Context

An imported bundle whose payload matched an active local tile used to add
its wins and losses to that tile, as reinforcement from another colony's
trail. In `examples/fleet_exchange.rs`, an agent whose provider was failing
received hundreds of wins for the failing model from an agent whose provider
still worked, and re-ranked more slowly than an agent on its own.

## Decision

A bundle's record is adopted only when the bundle fills a vacancy, arrives
in the job's seed phase, or rediscovers a swept tile. A bundle that matches
an active local tile changes nothing; the outcome is `ImportOutcome::Restated`.

## Consequences

- Imported evidence never deepens the record of a tile the store already
  has. Another store's wins were earned in another store's world.
- The rule matches `Convergence`, which counts lineages rather than copies.
- Exchange pays where starting from a finder's evidence matters: a large
  catalog, expensive failures, or a discovery that took many failures to
  find. With a two-model catalog the head start is small, and the example
  says so.
