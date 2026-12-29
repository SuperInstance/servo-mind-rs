# Design notes

These notes are for people using the crate in earnest. Each section is a
decision you will make, with the reasoning and a runnable example. The
examples are compiled and run as part of the test suite.

## Choosing parameters

[`Params`] has seven fields. The defaults are a starting point, not a
recommendation; the simulations in `examples/` show how sensitive behaviour
is to two of them.

| Field | Default | Raise it when | Lower it when |
|---|---|---|---|
| `retention` | `0.99` | the world changes slowly and evidence should accumulate | the world changes fast and old evidence misleads |
| `min_evidence` | `0.5` | you want unused tiles forgotten sooner | you want unused tiles kept longer |
| `discredit_upper` | `0.4` | you want tiles written off more readily | a few failures should not be fatal |
| `confidence` | `P95` | you want to be surer before trusting or writing off | you are willing to act on less |
| `seed_phase` | `3` | you want more alternatives per job before the disproof rule applies, for example a catalog of five models per task | you want the disproof rule from the first claim |
| `explore_rate` | `0.05` | the world is changing and probes keep missing it | probing is expensive and the world is stable |
| `outcome_window` | `256` | the servo reacts too nervously | the servo reacts too slowly |

The last row is worth dwelling on. The servo reads the most recent
`outcome_window` outcomes. A large window makes it steady but slow to notice
a change; a small window makes it quick but jittery. In the `sim_feedback`
simulation the default window made the servo slower to react than a plain
sweep when the world inverted, because the window still held the good old
outcomes. If your epochs are short relative to the window, shrink it.

```rust
use servo_mind::Params;

// A store in a fast-changing environment: forget quickly, write off readily,
// and let the servo see only the last 100 outcomes.
let params = Params {
    retention: 0.97,
    discredit_upper: 0.45,
    outcome_window: 100,
    ..Params::default()
};
assert_eq!(params.retention, 0.97);
```

Every field is validated when the store is created or the parameters change,
and an out-of-range value is an error rather than a silent clamp.

```rust
use servo_mind::{Error, Store};

let error = Store::<u8>::new(servo_mind::Params { retention: 1.5, ..Default::default() }).unwrap_err();
assert_eq!(error, Error::InvalidParams { param: "retention", value: 1.5 });
```

## What a tick means

Evidence evaporates per tick, and a tick is one event: one admission, one
outcome, one sweep, one idle tick. So `retention = 0.99` means "one percent
of the evidence disappears per event", not per second or per request.

If your store sees long idle periods, tell it, or nothing will ever go stale
while it is unused:

```rust
use servo_mind::{Candidate, Params, Store};

let mut store = Store::<u8>::new(Params::default())?;
let root = store.root_scope();
let a = store.agent("a");
let tile = store.admit(Candidate::new("greet", root, a, 0))?.id().ok_or("admitted")?;

// The process was idle for a while. Say so.
store.advance(500);
assert_eq!(store.sweep().len(), 1, "an untried tile is forgotten after a long idle period");
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Payloads

The payload is your type. It must be `Clone` and `PartialEq`, because the
event log keeps a copy of every admission and the gate compares payloads to
spot restatements. Use `Arc` for payloads that are expensive to clone:

```rust
use std::sync::Arc;

use servo_mind::{Candidate, Params, Store};

#[derive(Clone, Debug, PartialEq)]
struct Recipe { steps: Vec<String> }

let mut store = Store::new(Params::default())?;
let root = store.root_scope();
let a = store.agent("a");
let recipe = Arc::new(Recipe { steps: vec!["cream the butter".into(), "add the sugar".into()] });
store.admit(Candidate::new("cookies", root, a, recipe))?;
assert_eq!(store.len(), 1);
# Ok::<(), Box<dyn std::error::Error>>(())
```

Equality is what "restatement" means. Two payloads that say the same thing
in different words are two tiles, not one; if that matters to you, normalise
the payload before admitting it.

## Epochs

Call [`Servo::cycle`] at whatever cadence counts as an epoch for you. The
servo does nothing until it has seen `min_outcomes` outcomes (20 by default),
so very short epochs will produce no adjustments at all. A reasonable rule is
an epoch per 50 to 200 outcomes, or once per batch of work.

```rust
use servo_mind::{Candidate, Servo, Store};

let mut store = Store::<u8>::new(servo_mind::Params::default())?;
let root = store.root_scope();
let a = store.agent("a");
let tile = store.admit(Candidate::new("greet", root, a, 0))?.id().ok_or("admitted")?;
let mut servo = Servo::default();

for epoch in 0..5 {
    for _ in 0..50 {
        store.record_outcome(tile, true)?;
    }
    let report = servo.cycle(&mut store)?;
    assert_eq!(report.snapshot.epoch, epoch as u64 + 1);
}
// Five healthy epochs: evidence is being kept for longer than at the start.
assert!(store.params().retention > 0.99);
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Pinned tiles

Pin a tile to protect it from the sweep: seed knowledge, operator-curated
facts, or a handle produced by [`Store::fold`], which is pinned for you. A
pinned tile can still be superseded or retracted; pinning only stops the
sweep.

```rust
use servo_mind::{Candidate, Params, Store};

let mut store = Store::new(Params { seed_phase: 0, ..Params::default() })?;
let root = store.root_scope();
let a = store.agent("operator");
let axiom = store.admit(Candidate::new("identity", root, a, "the customer is always right").pin())?.id().ok_or("admitted")?;

store.advance(10_000);
assert!(store.get(axiom).ok_or("missing")?.is_active());
assert!(store.sweep().is_empty());
# Ok::<(), Box<dyn std::error::Error>>(())
```

## A custom desire

The built-in [`Hunger`] weighs the three kinds of blind spot. A custom
[`Desire`] can do anything with the store: prefer the scope a user is
working in, ignore tiles that are expensive to test, or zero in on contested
jobs.

```rust
use servo_mind::{BlindSpot, Candidate, Desire, Params, Prober, ProbeTarget, Store};

/// Hungry only for contested jobs in the scope named `focus`.
struct SettleContests { focus: String }

impl<P> Desire<P> for SettleContests {
    fn hunger(&self, spot: &BlindSpot, store: &Store<P>) -> f64 {
        match &spot.target {
            ProbeTarget::Consistency { scope, .. } => {
                if store.scope_name(*scope).ok() == Some(self.focus.as_str()) { 1.0 } else { 0.0 }
            }
            _ => 0.0,
        }
    }
}

let mut store = Store::new(Params { seed_phase: 5, explore_rate: 0.0, ..Params::default() })?;
let kitchen = store.scope("kitchen", store.root_scope())?;
let a = store.agent("a");
store.admit(Candidate::new("fire-extinguisher", kitchen, a, "water"))?;
store.admit(Candidate::new("fire-extinguisher", kitchen, a, "powder"))?;

let probe = Prober::seed(1).next(&store, &SettleContests { focus: "kitchen".into() }).ok_or("blind spots exist")?;
assert!(matches!(probe.target, ProbeTarget::Consistency { scope, .. } if scope == kitchen));
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Convergence in a fleet

[`Convergence`] is separate from the store on purpose: it does not need
payloads, and it can run where observations arrive rather than where tiles
live. Give every observation a [`Lineage`]; reuse a lineage when an agent
got a claim from another agent, and mint a new one when an agent found
something itself.

```rust
use servo_mind::{AgentId, Convergence, Lineage, Subject};

let mut fleet = Convergence::new(3, 0.8)?;
let depth = Subject::of("shelf-depth");

// Three agents, three independent soundings: converged.
for agent in 0..3_u64 {
    fleet.observe(depth, AgentId::from_raw(agent), Lineage::new(agent), 40);
}
assert!(fleet.report(depth).converged);

// A hundred agents who all heard it from agent 0: still three lineages.
for agent in 3..103_u64 {
    fleet.observe(depth, AgentId::from_raw(agent), Lineage::new(0), 40);
}
let report = fleet.report(depth);
assert_eq!(report.independent, 3);
assert!(report.converged);
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Persisting a store

With the `serde` feature, the event log is data. Serialize
[`Store::events`], and rebuild with [`Store::replay`]. Replaying validates
every event, so a log that was truncated or edited is rejected with the
position of the first bad event rather than silently producing a different
store.

```rust
use servo_mind::{Event, Params, Store};

let mut store = Store::<u8>::new(Params::default())?;
let log: Vec<Event<u8>> = store.events().to_vec();

let rebuilt = Store::replay(&log)?;
assert_eq!(rebuilt.fingerprint(), store.fingerprint());

// An edited log is refused, with the position of the damage.
let error = Store::<u8>::replay(&log[1..]).unwrap_err();
assert!(matches!(error, servo_mind::Error::Replay { at: 0, .. }));
# Ok::<(), Box<dyn std::error::Error>>(())
```

The log grows with the store. `Store::compact` replaces it with a checkpoint:
the store's current state as two events, a parameters event and an
`Event::Checkpoint`. Everything the store knows survives, including raw
counts, tombstones, the sweep's causes, and the parameters; only the history
is let go of. The checkpoint does not move the clock, and events recorded
after it continue from where the clock was.

```rust
use servo_mind::{Candidate, Params, Store};

let mut store = Store::<u8>::new(Params::default())?;
let root = store.root_scope();
let a = store.agent("a");
let tile = store.admit(Candidate::new("greet", root, a, 0))?.id().ok_or("admitted")?;
for _ in 0..30 {
    store.record_outcome(tile, true)?;
}
let before = store.fingerprint();
let replaced = store.compact();
assert_eq!(replaced, store.events().len() + replaced - 2);
assert_eq!(store.events().len(), 2);
assert_eq!(store.fingerprint(), before, "the store is unchanged");
assert_eq!(Store::replay(store.events())?.fingerprint(), before, "and the compacted log replays");
# Ok::<(), Box<dyn std::error::Error>>(())
```

Compact when the audit trail is no longer needed. A checkpoint is validated
on replay like any other event: the tiles must be in identifier order, the
root scope must have no parent, and so on, and a damaged checkpoint is
refused with its position.

One detail for anyone persisting through JSON. A tile's evaporated evidence
is stored as floating-point numbers, and `serde_json` parses those
approximately unless its `float_roundtrip` feature is on. Without it a
reloaded store can differ from the one that was saved in the last digit of
some evidence. Nothing about its behaviour changes, but its fingerprint
will. Turn the feature on if fingerprints are compared across a save.

## Choosing a tile

`Store::choose` is the read half of the loop every deployment runs. It
returns the strongest active tile for a job in a room, and with probability
`explore_rate` a uniformly random active tile instead. Strength is the
evaporated success rate, and a tile with no evidence is neutral, `0.5`, so a
new tile gets its turn before a tile whose record is poor and after one
whose record is good.

The store ranks by rate rather than by the lower bound of each tile's
credible interval, and that is a decision rather than an oversight. Lower
bounds are harsh on small samples: one failure drives a new tile's bound
near zero, and nothing but exploration brings it back. On the simulation
worlds that cost more than the lucky starts it prevented. A short record
that outranks a long one costs a few requests; evaporation bounds the
damage, because a streak fades like any other evidence. `Tile::lower_bound`
is public for applications that prefer the conservative order and explore
enough to pay for it.

```rust
use servo_mind::{Candidate, Params, Rng, Store};

let mut store = Store::new(Params { explore_rate: 0.0, seed_phase: 2, ..Params::default() })?;
let root = store.root_scope();
let a = store.agent("a");
let best = store.admit(Candidate::new("greet", root, a, "best"))?.id().ok_or("admitted")?;
store.admit(Candidate::new("greet", root, a, "other"))?;
for _ in 0..40 {
    store.record_outcome(best, true)?;
}
// With no exploration, choose is always the strongest tile.
let mut rng = Rng::seed(1);
assert_eq!(store.choose("greet", root, &mut rng).map(|tile| tile.id()), Some(best));
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Exchanging tiles between stores

`Store::export` packs a tile into a `TileBundle`: its job, its room as a
path of names, its payload, the agent and store that found it, its record,
and its lineage. `Store::import` resolves the room, registering any that do
not exist yet, registers the foreign agent under `"<origin>@<node>"`, and
hands the bundle to the gate. Three things can happen. The bundle fills a
vacancy, arrives in the job's seed phase, or rediscovers a swept tile, and
is adopted with its record. The job already has a tile with the same
payload, and nothing changes. Or the job has a tile with different content
and the bundle does not name it, and the gate's rejection stands.

The second case is the one worth a decision record. The importer used to add
the bundle's record to the local tile, as reinforcement from another
colony's trail. In a fleet whose members see different conditions, that kept
a failing tile afloat: an agent whose provider had failed received hundreds
of wins from an agent whose provider still worked, and re-ranked more
slowly than if it had been alone. A copy is not evidence. The same principle
that lets `Convergence` ignore copies applies to records: another store's
wins were earned in another store's world. A bundle's record is adopted only
when it fills a vacancy, which is where it does the most good: an agent
starts from the finder's evidence instead of from nothing.

```rust
use servo_mind::{Candidate, ImportOutcome, Params, Store};

let mut scout = Store::new(Params { node_id: 1, ..Params::default() })?;
let mut worker = Store::new(Params { node_id: 2, ..Params::default() })?;
let finder = scout.agent("finder");
let tile = scout.admit(Candidate::new("deploy", scout.root_scope(), finder, "blue-green"))?.id().ok_or("admitted")?;
let local = worker.agent("local");
let mine = worker.admit(Candidate::new("deploy", worker.root_scope(), local, "blue-green"))?.id().ok_or("admitted")?;

assert_eq!(worker.import(scout.export(tile)?)?, ImportOutcome::Restated { id: mine });
assert_eq!(worker.get(mine).ok_or("tile")?.wins(), 0, "this store's record stands");
# Ok::<(), Box<dyn std::error::Error>>(())
```

Every store in a fleet needs its own `Params::node_id`. A tile's lineage is
derived when it is admitted from the node identifier and the tile's content,
so two stores that discover the same thing independently derive two
lineages, and `Convergence` counts them as the two discoveries they are.
Give two stores the same `node_id` and their discoveries collide.

[`Params`]: crate::Params
[`Servo::cycle`]: crate::Servo::cycle
[`Store::fold`]: crate::Store::fold
[`Hunger`]: crate::Hunger
[`Desire`]: crate::Desire
[`Convergence`]: crate::Convergence
[`Lineage`]: crate::Lineage
[`Store::events`]: crate::Store::events
[`Store::replay`]: crate::Store::replay
