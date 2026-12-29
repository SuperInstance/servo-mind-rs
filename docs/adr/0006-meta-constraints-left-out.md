# ADR 0006: meta-constraints and the transfer-function model are left out

**Status:** accepted

## Context

The Python prototype has two more learners: `MetaConstraint`, which searches
a histogram of past enforcements for the threshold with the best win rate,
and `TransferFunctionModel`, which does the same for constraint strength.
Both are unbounded in what they will try and untested against a changing
world.

## Decision

Neither is ported in 0.1. The servo's two bounded rules (win-rate bands move
retention; win-rate trend moves exploration) cover the behaviour the
simulations exercise, and a smaller surface is easier to keep consistent.

## Consequences

- Applications that want a learned threshold can build one from the store's
  own data: `recent_outcomes` and `Tile::evidence` are public.
- Revisit this record if a use case shows the two rules are not enough. The
  property tests and the simulation harness are in place to check a third.
