# ADR 0005: the servo changes the rules only at epoch boundaries

**Status:** accepted

## Context

The essays identify the hardest part of the system as consistency: an agent
learning from the gate cannot build a model of what the gate wants if the
gate's rules change with every outcome.

## Decision

`Servo::cycle` is the only place the store's parameters are adjusted
automatically. One cycle is one epoch. It reads the recent outcomes, computes
at most two adjustments, applies them, and sweeps. Each adjustment moves a
parameter by a bounded step within a fixed range.

## Consequences

- Within an epoch the gate and the sweep behave identically for identical
  inputs. This is tested directly.
- The servo cannot make a store invalid: the adjusted parameters go through
  `Store::set_params`, which validates them.
- The servo reacts as fast as its window. The default 256-outcome window made
  it slow to respond to a sudden change in the simulations, which is a
  documented limitation and a tuning parameter (`outcome_window`).
