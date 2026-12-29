# Correspondence with the Python prototype

The fleet's Python [`servo-mind`](https://github.com/SuperInstance/servo-mind)
is the research prototype this crate implements. The crate is a clean
implementation of the same ideas, not a line-by-line port: the prototype
reads the wall clock and uses unseeded randomness, which makes its behaviour
impossible to reproduce, and it depends on a `core.tile_lifecycle` module
that is not in its repository. This page lists what corresponds to what, so
someone who knows the Python can find their way around the Rust.

| Python | Rust | What changed |
|---|---|---|
| `core.tile_lifecycle.TileStore` | `Store` | Event-sourced and replayable; no wall clock. |
| `Tile` (id, type, content, confidence, win/loss counts) | `Tile<P>` with a payload, a job, a scope, an origin, wins and losses | Confidence is derived from the record instead of being a stored field the caller sets. |
| `DisproofOnlyGate` | `Store::admit`, `Store::preview`, `gate` | Four named admission routes including rediscovery; every rejection has a reason code. |
| `MortalitySweep` (bottom 15% by win rate) | `Store::sweep` | Evidence-based: stale or discredited, never a quota. |
| `TileCancerDetector` | none | Accuracy falling at scale is what the sweep's discrediting rule handles continuously. |
| `FeedbackProcessor` | `FeedbackProcessor` | Same win-rate bands (0.7 and 0.4) and the same bounded exponential step; acts on retention and exploration instead of a mortality quota. |
| `MetaConstraint` | none | See ADR 0006. |
| `TransferFunctionModel` | none | See ADR 0006. |
| `ServoMind.cycle()` | `Servo::cycle()` | Same shape: read, adjust, apply, sweep. Parameters change only here. |
| `core.active_probe.BoundaryProbe` | `ProbeTarget::Boundary` | A blind spot is a wide credible interval rather than a confidence perturbation. |
| `ConsistencyProbe` | `ProbeTarget::Consistency` | Contest detection is based on the evidence gap between the top two active tiles. |
| `CoverageProbe` | `ProbeTarget::Coverage` | A scope with no active tiles. |
| `Desire` (explore/refine/verify weights 0.5/0.3/0.2) | `Hunger` (boundary/coverage/consistency weights 0.5/0.3/0.2) | Same weights, same intent; a pluggable trait. |
| `core.desire_loop.HungerSignal` | `BlindSpot::uncertainty` and `Desire` | Hunger is a score per blind spot rather than one level for the system. |
| `core.fleet_intel.CollectiveTerrain.detect_convergence` | `Convergence` | Counts lineages rather than agents. |
| `core.scale_fold.ScaleFoldEngine` (`fold_up`, `unfold`) | `Store::fold`, `Store::unfold` | Folding is lossless and logged; the handle is a pinned tile. |
| `time.time()` timestamps | `Tick`, `Stamp` | Logical time; Lamport stamps for fleets. |
| `random` | `Rng` | Seeded and reproducible. |

## Behaviour the Python has that the crate does not

- `FeedbackProcessor` adjusts `confidence_floor` and `ricci_alpha`, which are
  parameters of other fleet components. The crate adjusts only its own
  parameters; an application can read `Snapshot` and `Adjustment` and drive
  other components from them.
- `EmergenceTracker` (levels L0 to L7) has no counterpart. It describes a
  ladder; the crate implements the mechanisms and lets applications measure
  their own levels.
