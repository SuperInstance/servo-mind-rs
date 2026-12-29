# ADR 0008: a checkpoint replaces the log without changing the store

**Status:** accepted

## Context

A store is its event log, and a long-lived store accumulates events that
describe tiles that no longer matter: admissions of tiles long superseded,
outcomes on tiles long swept. The 0.1.0 design said to start a fresh store
and re-admit the active tiles when the log grew too large. That loses raw
counts, tombstones, the sweep's causes, and the clock, and it is work for
every application.

## Decision

`Store::compact` replaces the log with two events: the parameters, and an
`Event::Checkpoint` holding the store's whole state. Replay validates a
checkpoint like any other event and restores from it. The checkpoint does
not move the clock.

## Consequences

- A compacted store is identical to the store before compaction, by
  fingerprint, and its log replays to the same store.
- The audit trail is gone after compaction. The documentation says to compact
  only when it is no longer needed.
- The clock and the event count are no longer equal after a compaction. The
  property tests state the weaker invariant that holds.
