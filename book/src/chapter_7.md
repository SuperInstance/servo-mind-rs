# Tuning and pitfalls

The default parameters are a starting point that the crate's own simulations
found reasonable. This chapter is about which ones to change, and the four
mistakes every first deployment makes, all of which the crate's own examples
made on their way here.

## The parameters

| Parameter | Default | Change it when |
|---|---|---|
| `retention` | `0.99` | You want the store to re-rank tiles faster (lower) or remember longer (higher). A tile's record covers about `1 / (1 - retention)` recent outcomes. |
| `explore_rate` | `0.05` | Failures are cheap and the world changes often (higher), or every request matters and the world is stable (lower). |
| `seed_phase` | `3` | Your catalog has more alternatives per job than three. Set it to the catalog's size. |
| `min_evidence` | `0.5` | You want unused tiles forgotten sooner (higher) or kept longer (lower). |
| `discredit_upper` | `0.4` | You want failing tiles removed sooner (higher) or given more chances (lower). |
| `outcome_window` | `256` | Your traffic is slow enough that 256 outcomes span too long for the servo to notice a change. |
| `node_id` | `0` | Always, in a fleet. Every store needs a distinct value. |

## Pitfall 1: a tick is a unit of forgetting

Every event is a tick, and every tick evaporates one percent of every tile's
evidence. A busy store therefore forgets faster, in wall-clock terms, than a
quiet one. A store that serves a thousand requests a minute re-ranks a tile
on its last hundred requests; the same store at ten requests a minute takes
ten minutes to do the same.

If that is wrong for your setting, change `retention`. Lower it for a busy
store that should still remember yesterday, raise it for a quiet one that
should re-rank sooner. And call `advance` for idle time, or nothing will be
forgotten while your program waits.

## Pitfall 2: the seed phase is per job

Only the first `seed_phase` tiles for each job are admitted without naming
what they beat. A program that seeds a catalog of five models for each of ten
tasks needs `seed_phase: 5`. With the default of three, the fourth and fifth
models are rejected, quietly: `Store::admit` returns an `Admission` that says
`Rejected(NoDisproof)`, not an error.

```rust
use servo_mind::{Admission, Candidate, Params, Rejection, Store};

let mut store = Store::new(Params::default())?;
let root = store.root_scope();
let a = store.agent("a");
for model in ["a", "b", "c", "d"] {
    let verdict = store.admit(Candidate::new("job", root, a, model))?;
    if model == "d" {
        assert_eq!(verdict.rejection(), Some(&Rejection::NoDisproof), "the fourth tile needs a disproof");
    } else {
        assert!(verdict.is_admitted());
    }
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

Always look at the `Admission` you get back. It is how the store tells you a
claim did not get in.

## Pitfall 3: a job with one tile has nothing to fall back on

The sweep removes tiles nobody uses. Exploration uses tiles at random, so a
tile that is not the favourite is used rarely, and in a store with many jobs
it is used rarely enough to go stale. Sooner or later each job is down to
one tile. When that tile stops working, the store keeps serving it until the
sweep discredits it, which takes a run of failures.

Two habits prevent this. Pin the tiles in a curated catalog so they are never
swept; they still fall in rank when they fail. And answer
`ProbeTarget::Uncontested` blind spots by re-admitting the alternatives.

## Pitfall 4: a rediscovery starts clean

Re-admitting a tile the sweep removed is a rediscovery, and the gate gives
the new tile a clean record. That is right for an idea that was forgotten
for being unused, and wrong for an idea that was just discredited: if your
catalog re-admits it immediately, your program hands it the traffic again on
the strength of the clean record. Keep tiles the sweep discredited out of
your catalog for a while. `Servo::cycle` returns a report whose `swept`
field lists them.

## Reading the results page

`docs/RESULTS.md` reports what four deterministic simulations found about the
theory's claims, including where the crate's own mechanisms underperformed.
Two findings matter for tuning. Evaporation at three percent did better than
the default one percent on a world that changes, and never forgetting was
worst of all. And the servo did not beat the default retention on its own;
it is a way to keep a store inside a range, not a way to find the range.

Each simulation is seeded and prints the same numbers on every machine. Run
them with `cargo run --release --example sim_feedback`, and the three others
named in the results page.
