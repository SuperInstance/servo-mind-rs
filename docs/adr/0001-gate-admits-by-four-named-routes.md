# ADR 0001: the gate admits by four named routes

**Status:** accepted

## Context

The theory's rule is that a new tile must falsify an existing one. Taken
literally, a new store could never accept its first tile, and a tile removed
by the sweep could never come back once the world changed. The Python
prototype handled the first case with a seed phase and did not handle the
second.

## Decision

`Store::admit` reports which of four routes admitted a candidate:

1. `Seed`: the store is still in its seed phase (`Params::seed_phase`).
2. `Vacancy`: nothing active fills this job in this scope.
3. `Falsifies`: the candidate names active competitors, which become
   superseded.
4. `Rediscovered`: the candidate's payload matches a tile the sweep removed.

Everything else is a `Rejection`, returned in the `Ok` arm: a restatement of
an active tile, a claim with no disproof for a filled job, a citation that is
stale, unknown, or foreign, or an empty job name.

## Consequences

- The disproof rule holds for anything that is active. A candidate can only
  enter a filled job by disproving a competitor.
- Forgetting is reversible. Knowledge that was stale, or that stopped working
  in a world that has since changed, can return with a fresh record. This is
  what let the simulations show that the sweep speeds up correction after a
  change (`docs/RESULTS.md`, experiment 1).
- Rejections are data. An agent learning from the gate gets a reason code it
  can act on, and a rejection is not an error.
- The gate is a pure function of store state and candidate. `Store::preview`
  exposes it without side effects, and the property tests check that an
  admitted preview becomes real with the identifier it promised.
