# Theory map

This page is the bridge between [servo-mind-theory](https://github.com/SuperInstance/servo-mind-theory)
and this crate. Each row takes one idea from the essays, names the mechanism
that implements it, states the design decision in a sentence, and points at
the test that holds the mechanism to its word. The decision records in
`adr/` give the reasoning behind the decisions that were not obvious.

The essays are written in metaphor. That is their strength and the reason
this page exists: a metaphor cannot be tested, a mechanism can.

| Essay idea | Mechanism | Decision in one sentence | Checked by |
|---|---|---|---|
| The encoder measures the gap between command and result; that gap is the system's self-knowledge (THEORY §1) | `Store::record_outcome`; `Gap` for numeric residuals | Outcomes are one bit each; a numeric gap is quantised by the caller with `Gap::within`. | `tests/servo.rs`, `sim_feedback` |
| Tiles carry win/loss records (PRECISION-EMERGENCE, threshold 2) | `Tile` with wins and losses; `Beta` for the smoothed rate | A uniform prior of one win and one loss is mixed in, so one lucky win outranks nothing. | `tests/fold.rs`, `tests/properties.rs` |
| The mortality sweep prunes low win-rate tiles (SUPERCOLONY) | `Store::sweep` | Removal is evidence-based, not quota-based: nothing is removed when nothing deserves it. | `tests/sweep.rs` |
| Pheromone trails evaporate when not reinforced (SUPERCOLONY, "the scent trail is the context window") | `Params::retention`; `Beta::decayed`; `Tile::freshness`; `Tile::evidence` | Every tick evaporates a share of every tile's evidence and each outcome deposits a unit, so a trail in use is reinforced faster than it evaporates and a trail nobody uses fades. Wins and losses fade at the same rate, so evaporation drains confidence without changing the observed rate. | `tests/sweep.rs`, `sim_evaporation` |
| New tiles must falsify existing ones: the `DisproofOnlyGate` (INTENTION-BEFORE-EVOLUTION, EGG) | `Store::admit`, `Store::preview`, `gate` | A claim is admitted by one of four named routes: seed, vacancy, falsification, rediscovery. Everything else is a rejection value, not an error. | `tests/gate.rs`, `tests/properties.rs` |
| The seed phase is the egg (EGG) | `Params::seed_phase` | The disproof rule is waived for the first `n` tiles of each job, so a new store can be stocked with alternatives for every job. | `tests/gate.rs` |
| The cowboy's consistency: an inconsistent gate cannot be learned from (INTENTION-BEFORE-EVOLUTION) | the gate as a pure function; `Servo` epochs | The verdict depends only on store state and candidate, and the rules change only at epoch boundaries, in bounded steps. | `tests/properties.rs`, `tests/servo.rs` |
| Lamport clocks order events: the T dimension (THEORY §3) | `Tick`, `Stamp` | Time is logical: one tick per event, no wall clock, so a store is a pure function of its log. | `tests/replay.rs`, `tests/properties.rs` |
| Room ↔ tile folding: the S dimension (THEORY §3, ARCHITECTURE §8) | `Store::fold`, `Store::unfold`, `TileKind::FoldedScope` | Folding creates a pinned handle in the parent scope and moves nothing; unfolding is lossless. | `tests/fold.rs` |
| Tiles are named by their job, not their composition (THEORY §4) | `Tile::job`; `Store::candidates`; `Store::best` | Several tiles can hold one job at once; they compete and the strongest is returned. | `tests/fold.rs` |
| Active sonar: emit a probe, listen to the echo, map the boundary (CONVERGENT-SONAR) | `Store::blind_spots`, `ProbeTarget` | Three kinds of blind spot: wide intervals, empty scopes, unresolved contests. | `tests/probe.rs` |
| The desire loop: hunger, not a parameter schedule, drives probing (DESIRE-DRIVEN-ABSTRACTION) | `Desire`, `Hunger`, `Prober` | A desire is a scoring function over blind spots; the built-in one weights the three kinds. | `tests/probe.rs`, `sim_explorer_ratio` |
| Genetic variation is durability: identical ants die together (SUPERCOLONY) | `Params::explore_rate`; `Rng` | A seeded share of random probes; identical agents with identical seeds still need it because the world differs. | `tests/probe.rs`, `sim_explorer_ratio` |
| Convergence, not voting: enough shadows from enough angles (INTELLIGENCE-AT-SCALE §5, SIGHT-WITHOUT-EYES) | `Convergence`, `Lineage`, `Subject` | Only distinct lineages count as independent; a copy shares its source's lineage. | `tests/fleet.rs`, `sim_convergence` |
| Three channels of adaptation at different speeds (EGG) | slow: your model; medium: `Servo` on `Params`; fast: the tiles themselves | The crate owns the middle and fast channels and knows nothing about the slow one. | `tests/servo.rs` |
| The feedback processor reads the encoder and adjusts the parameters (servo-mind `servo_mind.py`) | `FeedbackProcessor`, `Servo::cycle` | Two signals: win-rate bands move retention, win-rate trend moves exploration. Every step is bounded. | `tests/servo.rs`, `tests/properties.rs` |
| Meta-constraints learn their own threshold from enforcement history (servo-mind `MetaConstraint`) | not implemented | See ADR 0006. |

## Ideas deliberately left out

The essays contain more than a library should. These were considered and
not built, with the reason:

- **The Ricci flow and the geometric constraint engine.** They live in the
  fleet's `constraint-theory-core` crate. `servo-mind` is payload-generic and
  does not depend on it; a tile can hold that crate's tile type.
- **Meta-constraints and the transfer-function model** from the Python
  prototype. Both are histogram learners over a one-dimensional parameter.
  The servo's two bounded rules cover the cases the simulations exercise, and
  a smaller surface is easier to keep consistent. See ADR 0006.
- **The emergence ladder (L0 to L7).** It is a description, not a mechanism.
  The levels that have a mechanism are listed above.
- **Agent lifecycle, rooms as running processes, inter-agent transport.**
  Those are the fleet's `cocapn-*` and `plato-*` crates. This crate is the
  scoring and forgetting that such systems call into.
