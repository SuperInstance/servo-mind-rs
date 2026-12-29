# Overview

This page is the long-form guide. It explains the model the crate is built
on, then walks through each part in the order you would meet it.

## The model

A **store** holds **tiles**. A tile is one piece of knowledge with a track
record: what it is *for* (its **job**), where it lives (its **scope**, or
room), who produced it (its **origin**, or agent), and what it says (its
**payload**, which is entirely your type).

Tiles are scored by evidence. Every time a tile is used, you record whether
it worked. The record is kept as a pair of counts, and three things are done
with it:

1. **Scoring.** The success rate is smoothed with one assumed win and one
   assumed loss, so a tile that worked once does not outrank a tile that
   worked ninety times out of a hundred.
2. **Bounding.** A credible interval says how sure the store is. A tile is
   only as trusted as the *lower* end of its interval, and only written off
   when its *upper* end is low. One failure never discredits a tile, because
   the interval is too wide to conclude anything.
3. **Evaporation.** Evidence fades over logical time unless refreshed. A tile
   nobody has used for a while knows less than its raw counts suggest. This
   is the pheromone trail no ant has walked down this week.

Logical time is a **tick**: every change to the store advances a counter by
one. There is no wall clock. That is what makes a store's state a pure
function of its history, and what makes [`Store::replay`] exact.

## The gate

A candidate becomes a tile through the **gate**. The rule is that a new claim
must *disprove or extend* what is already there. Concretely a candidate is
admitted by one of four routes:

- **Seed.** The first few admissions (three by default) do not need a
  disproof, so a new store has something on its shelves.
- **Vacancy.** Nothing active fills this job in this scope yet.
- **Falsifies.** The candidate names the active tiles it disproves. They
  become `Superseded`; the new tile takes their place.
- **Rediscovered.** The candidate carries the same content as a tile the
  sweep removed earlier. It starts with a fresh record.

Anything else is rejected: a restatement of an active tile, a claim with no
disproof for a job that is already filled, a citation of a tile that is not
active or not a competitor, an empty job name. A rejection is a value, not an
error, because it is the gate doing its job.

```rust
use servo_mind::{Candidate, Params, Rejection, Store};

let mut store = Store::new(Params { seed_phase: 0, ..Params::default() })?;
let root = store.root_scope();
let a = store.agent("a");

let water = store.admit(Candidate::new("fire-extinguisher", root, a, "water"))?.id().ok_or("vacancy")?;

// Same job, new content, nothing disproved: turned away.
let vague = store.admit(Candidate::new("fire-extinguisher", root, a, "something else"))?;
assert_eq!(vague.rejection(), Some(&Rejection::NoDisproof));

// Same job, and it says what it replaces: admitted.
let powder = Candidate::new("fire-extinguisher", root, a, "powder").falsifies([water]);
assert!(store.admit(powder)?.is_admitted());
# Ok::<(), Box<dyn std::error::Error>>(())
```

Several tiles can be active for one job at once. They compete, and
[`Store::candidates`] ranks them by strength. That is the lookup the theory
calls *job naming*: ask for a fire-extinguisher and get whichever active tile
currently fills that role best, whatever it is made of.

## Evidence

Recording an outcome deposits one unit of evidence on the tile. Every tick
evaporates `1 - retention` of whatever is there, whether or not the tile is
being used, and every event is a tick. So a tile's evidence is an
exponentially weighted record of its recent outcomes: a tile in regular use
settles at about `1 / (1 - retention)` units, a hundred at the default, and
a tile nobody uses fades to nothing.

The consequence that matters for a deployment is that a long history does
not tie the store to a tile that has stopped working. At the default
retention, about 150 failures in a row take a tile's strength below 0.3,
whether it had 400 successes before them or 400,000: the successes have
evaporated, not been subtracted. The raw counts never change; what the
store may conclude from them does.

```rust
use servo_mind::{Candidate, Params, Store};

let mut store = Store::<u8>::new(Params::default())?;
let root = store.root_scope();
let a = store.agent("a");
let tile = store.admit(Candidate::new("greet", root, a, 0))?.id().ok_or("admitted")?;
let strength = |store: &Store<u8>| {
    store
        .get(tile)
        .map_or(0.0, |tile| tile.strength(store.params().retention, store.now()))
};

// A long run of success, then a change in the world.
for _ in 0..400 {
    store.record_outcome(tile, true)?;
}
assert!(strength(&store) > 0.95, "a deep record of success");
for _ in 0..150 {
    store.record_outcome(tile, false)?;
}
// 150 failures in a row outweigh 400 wins that are no longer recent.
assert!(strength(&store) < 0.3, "{:.2}", strength(&store));
assert_eq!(store.get(tile).ok_or("tile")?.wins(), 400, "the raw record is untouched");
# Ok::<(), Box<dyn std::error::Error>>(())
```

## The sweep

The **sweep** removes active tiles for one of two reasons, which are kept
apart because they are different failures:

- **Stale.** The tile's remaining evidence fell below `min_evidence`. This
  happens to good tiles and bad ones alike if nobody uses them. A newly
  admitted tile has no evidence yet, so every tile starts with one unit of
  *novelty* that evaporates from admission; an untried tile gets about 69
  ticks at the default retention before it can be forgotten.
- **Discredited.** Even the optimistic end of the tile's credible interval
  is below `discredit_upper`. It was tried enough to conclude that it does
  not work.

A pinned tile is never swept. Superseded and retracted tiles are left alone.
Swept tiles stay in the store as tombstones so their identifiers and history
remain meaningful, and so that the same content can be rediscovered later.

Unlike a quota-based sweep ("delete the bottom 15%"), this one removes
nothing when nothing deserves removal.

## The servo

Recording outcomes is only useful if something reads them back and changes
how the store behaves. The **servo** does that, once per *epoch*:

1. It reads the most recent outcomes and computes a smoothed win rate.
2. If the win rate is high it keeps evidence longer; if low, it forgets
   faster. If the win rate is falling it raises the rate of random
   exploration; if rising, it lowers it.
3. It applies the adjustments, each a bounded step, and then sweeps.

The rules only change at epoch boundaries. That is deliberate: an agent
learning from the gate needs the gate to be consistent, and a controller that
retunes itself every few seconds gives it nothing to learn from.

```rust
use servo_mind::{Candidate, Servo, Store};

let mut store = Store::new(servo_mind::Params::default())?;
let root = store.root_scope();
let a = store.agent("a");
let tile = store.admit(Candidate::new("greet", root, a, "hello"))?.id().ok_or("admitted")?;

let mut servo = Servo::default();
for _ in 0..40 {
    store.record_outcome(tile, false)?; // nothing is working
}
let before = store.params().retention;
servo.cycle(&mut store)?;
assert!(store.params().retention < before, "a struggling store forgets faster");
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Probing

A store that only waits for outcomes learns unevenly: the tiles that happen
to get used get refined, and the rest stay vague. [`Store::blind_spots`]
lists where knowledge is weak, in four kinds: a tile whose interval is wide
(a **boundary**), a scope with no active tiles (**coverage**), a job with
two or more active tiles the evidence has not separated (**consistency**),
and a job with exactly one active tile, which has nothing to fall back on
(an **uncontested** job).

A [`Desire`] scores blind spots; [`Hunger`] is the built-in one. A
[`Prober`] picks the highest-scoring blind spot, except that with probability
`explore_rate` it picks one at random instead. Exploration is seeded, so the
same store state and seed always produce the same probes.

## Convergence

When several agents describe the same thing, a majority vote cannot tell
independent agreement from copying. [`Convergence`] can: every observation
carries a [`Lineage`], observations that share a lineage are known to be
copies, and a subject counts as converged only when enough *distinct*
lineages agree.

## Folding

A scope can be folded into a single tile that lives in its parent scope. The
tile's job is the scope's name: the room's purpose, not its contents. It is a
handle, protected from the sweep. [`Store::unfold`] opens the room again.
Nothing moves in either direction; folding is a change of vantage, not of
contents.

## Choosing a tile

[`Store::choose`] is the read half of the loop every deployment runs. It
returns the strongest active tile for a job in a room, and with probability
`explore_rate` a random active tile instead:

```rust
use servo_mind::{Candidate, Params, Rng, Store};

let mut store = Store::new(Params::default())?;
let root = store.root_scope();
let router = store.agent("router");
for model in ["frontier", "mid", "small"] {
    store.admit(Candidate::new("summarize", root, router, model))?;
}
let mut rng = Rng::seed(1);
let model = store.choose("summarize", root, &mut rng).ok_or("the job has tiles")?.payload();
assert!(["frontier", "mid", "small"].contains(model));
# Ok::<(), Box<dyn std::error::Error>>(())
```

Record the outcome on whatever was used, and the loop is closed.

## Persistence

Every change is an [`Event`] in a log the store keeps. [`Store::events`]
returns the log; with the `serde` feature it can be serialized; and
[`Store::replay`] rebuilds an identical store from it.

The log grows with the store. [`Store::compact`] replaces it with a
checkpoint: the store's whole state in two events, valid anywhere the
events it replaces would have been. Nothing about the store changes, by
fingerprint; only the history is let go of.

### Durability is the caller's job

The crate does no file I/O at all. It never opens a file, never writes a
byte, never reads one. It hands back an event log and a way to replay it;
where that log is kept, and how it is kept safe, belongs to the
application.

Durability is therefore the caller's responsibility, and it has three
parts: flushing the bytes to the disk (`fsync`), replacing a file without
leaving a half-written one behind (write a temporary file beside the
target, flush it, then rename it over the target), and keeping a backup,
because a log that is written is a log that can be lost.

The envelope matters too. [`LogFile`](crate::LogFile) wraps a log with the
format version that wrote it, and [`LogFile::replay`](crate::LogFile::replay)
refuses a version it does not understand, so a log written by a future or
past build fails with one clear error instead of an opaque deserialization
error halfway through a replay. Raw event arrays written before the envelope
existed still replay with [`Store::replay`] if they contain only known
events, but an envelope is what new code should write.

`examples/persistence.rs` shows the pattern: a temporary file in the same
directory, `sync_all`, then a rename.

## Fleets

[`Store::export`] packs a tile into a [`TileBundle`] with its win and loss
counts and its lineage, and [`Store::import`] offers a bundle to the gate of
another store. A bundle that fills a vacancy is adopted, so an agent starts
from the finder's record instead of from nothing. The bundle carries the raw
counts, which never fade; the finder's *evaporated* evidence is not carried,
so an imported tile starts with more evidence than the tile it came from. A
bundle that matches a tile the store already has changes nothing: a copy is
not evidence. Copies keep the finder's lineage, which is what lets
[`Convergence`] count independent discoveries rather than copies. Every
store in a fleet needs its own `node_id`.

## What this crate does not do

- It does not call a model, run an agent, or touch the network. The payload is
  yours; the store only keeps score.
- It does not verify that a disproof is true. The gate checks that a
  candidate *names* an active competitor; whether it really disproves it is
  for outcomes to show.
- It does not sync between processes. The event log and the Lamport
  [`Stamp`] are the pieces for that; the transport is not included.

[`Store::replay`]: crate::Store::replay
[`Store::candidates`]: crate::Store::candidates
[`Store::blind_spots`]: crate::Store::blind_spots
[`Store::events`]: crate::Store::events
[`Store::unfold`]: crate::Store::unfold
[`Desire`]: crate::Desire
[`Hunger`]: crate::Hunger
[`Prober`]: crate::Prober
[`Convergence`]: crate::Convergence
[`Lineage`]: crate::Lineage
[`Event`]: crate::Event
[`Stamp`]: crate::Stamp
[`Store::choose`]: crate::Store::choose
[`Store::compact`]: crate::Store::compact
[`Store::export`]: crate::Store::export
[`Store::import`]: crate::Store::import
[`TileBundle`]: crate::TileBundle
