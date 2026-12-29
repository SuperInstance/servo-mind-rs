# ADR 0004: no dependencies by default

**Status:** accepted

## Context

The crate is meant to be embedded in agents that may run anywhere, including
without an operating system. Every dependency is a supply-chain surface and
a compile-time cost for something whose core is a few hundred lines of
arithmetic.

## Decision

The default build has no dependencies and needs only `alloc`. The two things
that would otherwise need one are implemented in the crate:

- A square root (Newton's method from a bit-level first estimate), because
  `core` has no `f64::sqrt` and the credible interval needs one.
- A seeded generator (SplitMix64 seeding xoshiro256\*\*), for exploration.

The only optional dependency is `serde`, behind the feature of the same name.

## Consequences

- Credible intervals use the Wilson score interval with three tabulated
  z-scores rather than exact Beta quantiles, which would need a log-gamma
  function. The Wilson interval is closed-form and accurate for the evidence
  sizes a tile accumulates.
- The random generator is fast and reproducible and is documented as unfit
  for security.
- Anyone adding a dependency must justify it against this record.
