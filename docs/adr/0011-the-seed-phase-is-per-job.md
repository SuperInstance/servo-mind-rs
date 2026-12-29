# ADR 0011: the seed phase is counted per job

**Status:** accepted

## Context

The gate waives the disproof rule for a job's first tiles so that a new
store can be stocked. In 0.1.0 the count was per store: only the first
`seed_phase` admissions in the whole store were exempt. The recipe store in
`examples/recipes.rs` has two recipes for each of six jobs; with the default
of three, the alternatives for the second job onwards were rejected, and
because a rejection is a returned value rather than an error, nothing said
so. The store learned the wrong recipe for half its jobs.

## Decision

The count is per job in a room. The first `seed_phase` tiles admitted for a
job in a scope do not need to name what they beat, however many other jobs
the store holds.

## Consequences

- A catalog of `n` alternatives per task needs `seed_phase: n`, and the
  documentation and templates say so.
- `Store::admit` still returns a rejection as a value. The tutorial tells
  readers to look at it.
