# ADR 0007: convergence counts lineages, not agents

**Status:** accepted

## Context

The theory says that when independent agents describe the same thing the same
way, the structure is real, and that this is different from voting. A naive
implementation counts agents, which a copy-paste can inflate without limit.

## Decision

Every observation carries a `Lineage`. Observations that share a lineage are
copies and count once. A subject is converged when at least `min_independent`
distinct lineages agree and their share of lineages is at least
`min_agreement`. A lineage that reports a new claim counts for its latest one.

## Consequences

- A thousand copies of a false claim cannot outvote two independent
  discoveries (`docs/RESULTS.md`, experiment 3).
- Correctness depends on honest lineages. An application that mints a new
  lineage for every copy has built a vote; the crate cannot detect that.
- One source is never convergence. This is deliberate and is stated in the
  documentation.
