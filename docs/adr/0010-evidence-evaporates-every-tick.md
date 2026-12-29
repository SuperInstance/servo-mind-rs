# ADR 0010: evidence evaporates on every tick, used or not

**Status:** accepted

## Context

In 0.1.0 a tile's evidence decayed from its last outcome: elapsed ticks
since the tile was last used, times the retention rate. That is cheap to
compute lazily from integer counts, and it is wrong for the tiles that
matter most. A tile in constant use always has zero elapsed ticks, so its
record never faded: a model with 475 earlier wins needed about 475 failures
before it ranked below an alternative. The model router in
`examples/router.rs` served a failing provider for an entire simulated
outage, exactly like a fixed router would have. The servo could not help,
because its lever was retention and retention did nothing to a tile in use.

## Decision

Each tile keeps two records. The raw counts, `wins` and `losses`, still
count every outcome and never change. The evidence is a separate pair of
numbers that every outcome deposits one unit into and every tick multiplies
by the retention, folded lazily at read time and at each outcome. The store
ranks, sweeps, and probes on the evidence; it reports the raw counts.

## Consequences

- A tile's evidence is an exponentially weighted record of its recent
  outcomes, about `1 / (1 - retention)` of them at the default. A tile that
  stops working loses rank within about 150 failures, however long its
  history of success was.
- A store that is busy forgets faster in wall-clock terms than one that is
  quiet, because it sees more ticks. This is documented as the first thing
  to know about tuning.
- `Tile` holds floating-point numbers, so it no longer implements `Eq`, and
  `serde_json` needs its `float_roundtrip` feature for an exact reload.
- The simulations were re-run. Recording outcomes alone now corrects a
  store after a change, where before only the sweep did; never forgetting
  was the worst policy; and the servo did not beat the default retention.
  `docs/RESULTS.md` reports the new numbers.
