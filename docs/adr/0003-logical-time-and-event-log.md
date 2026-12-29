# ADR 0003: logical time and a replayable event log

**Status:** accepted

## Context

The Python prototype reads the wall clock and uses unseeded randomness. That
makes its state impossible to reproduce, which rules out replay, exact
regression tests, and property tests.

## Decision

A store has no wall clock and no randomness of its own. Every change is an
`Event` appended to a log, every event advances a logical `Tick` by one, and
`Store::replay` rebuilds a store from its log by validating and applying each
event in order. Iteration order is defined by identifiers: the store uses
ordered maps and vectors, never hash-order.

## Consequences

- Two stores given the same events are identical, checked by a fingerprint
  and by the property tests.
- Replaying an edited log is refused with the position of the first bad
  event. The store's own logs always replay; the property tests check this
  over random operation sequences, and found two real defects while doing so.
- Idle time must be stated explicitly with `Store::advance`, since there is
  no clock to notice it.
- The log grows with the store. Compaction is left to the application; the
  design notes describe the pattern.
