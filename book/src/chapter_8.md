# Where to go next

You have a store that admits claims, ranks them by evidence, forgets what
stops working, and can be saved, reloaded, and shared. The rest of the
repository has larger, commented programs built from the same pieces.

## The examples

Each is a complete program you can run from the repository root.

| Example | What it shows | Run |
|---|---|---|
| `quickstart` | A store from nothing to a decision in thirty lines. | `cargo run --example quickstart` |
| `router` | A model router that re-routes when a provider degrades, at a fraction of the cost of a fixed choice. | `cargo run --release --example router` |
| `recipes` | A coding agent's recipe store across several codebases, with pinned recipes and blind spots. | `cargo run --release --example recipes` |
| `fleet_exchange` | Three agents passing tiles to one another, and a convergence report on what the fleet knows. | `cargo run --release --example fleet_exchange` |
| `persistence` | Saving to a file, loading, and shrinking the file with compaction. | `cargo run --features serde --example persistence` |
| `gate`, `servo`, `probing`, `convergence`, `fold` | One mechanism each, in isolation. | `cargo run --example <name>` |
| `sim_*` | The four simulations behind `docs/RESULTS.md`. | `cargo run --release --example sim_feedback` |

## The templates

Two starting points live in `templates/`. Each is a complete crate that
depends on `servo-mind` and comes with a test, ready to copy and rename.

* `templates/router-agent` is an HTTP-shaped model router with a catalog,
  housekeeping, and the uncontested and cooldown habits from this tutorial.
* `templates/knowledge-cli` is a command-line tool that keeps a recipe store
  in a file, with commands to propose, use, and inspect recipes.

## The documentation

* `docs/DESIGN.md` explains every design decision and is tested alongside the
  code.
* `docs/THEORY_MAP.md` maps each claim in servo-mind-theory to the code that
  implements it and the test that checks it.
* `docs/RESULTS.md` reports what the simulations found, whether or not it
  supports the theory.
* `docs/adr/` records the decisions that shaped the crate and the
  alternatives that were rejected.
* The API reference is on docs.rs, and every public item has an example.

## A checklist for a new deployment

1. Give every store in a fleet its own `node_id`.
2. Set `seed_phase` to the size of your catalog.
3. Pin curated catalog entries.
4. Run the loop on every request: `choose`, act, `record_outcome`.
5. Run housekeeping every fifty to a hundred requests: `Servo::cycle`, then
   answer `Uncontested` blind spots.
6. Cap the servo's retention range to match how fast your world changes.
7. Keep tiles the sweep discredited out of your catalog for a while.
8. Call `advance` for idle time.
9. If you persist through JSON, turn on `serde_json`'s `float_roundtrip`.
10. Compact when you no longer need the audit trail.

If the store does something you cannot explain, read its event log. It says
which agent claimed what, and which outcomes moved the ranking, and it is
the first thing to look at.
