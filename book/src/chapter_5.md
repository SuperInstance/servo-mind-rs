# Keeping a store

A store is its event log. Every admission, outcome, sweep, and tick is an
event, and the store is exactly the result of applying its events in order.
Two things follow: the log can be replayed to rebuild the store, and it can
be inspected after the fact to see which agent claimed what and on what
evidence.

## Saving and loading

With the `serde` feature, every event serializes. Saving is writing
`Store::events`; loading is `Store::replay`.

```rust
use servo_mind::{Candidate, Event, Params, Store};

let mut store = Store::new(Params::default())?;
let root = store.root_scope();
let a = store.agent("a");
let tile = store.admit(Candidate::new("greet", root, a, "hello"))?.id().ok_or("admitted")?;
store.record_outcome(tile, true)?;

// In a real program this text goes to a file or a database.
let text = serde_json::to_string(store.events())?;
let log: Vec<Event<&str>> = serde_json::from_str(&text)?;
let rebuilt = Store::replay(&log)?;

assert_eq!(rebuilt.fingerprint(), store.fingerprint(), "the same store, bit for bit");
assert_eq!(rebuilt.get(tile).ok_or("tile")?.wins(), 1);
# Ok::<(), Box<dyn std::error::Error>>(())
```

`fingerprint` is a hash of everything in a store. Two stores with the same
fingerprint are the same store; it is how the crate's own tests check that
nothing was lost.

`serde_json` parses floating-point numbers approximately unless its
`float_roundtrip` feature is on. A tile's evaporated evidence is stored as
floating-point numbers, so without that feature a reloaded store can differ
from the one that was saved in the last digit of some evidence. Nothing
about its behaviour changes, but its fingerprint will. Turn the feature on
if you compare fingerprints across a save:

```toml
[dependencies]
serde_json = { version = "1", features = ["float_roundtrip"] }
```

## Compaction

A long-lived store accumulates events, and most of them describe tiles that
no longer matter. `Store::compact` replaces the log with a checkpoint: the
store's current state in two events. Everything the store knows survives,
including tombstones and raw counts. Only the history is let go of, so
compact when you no longer need the audit trail.

```rust
use servo_mind::{Candidate, Params, Store};

let mut store = Store::new(Params::default())?;
let root = store.root_scope();
let a = store.agent("a");
let tile = store.admit(Candidate::new("greet", root, a, "hello"))?.id().ok_or("admitted")?;
for _ in 0..50 {
    store.record_outcome(tile, true)?;
}
assert_eq!(store.events().len(), 53, "parameters, the agent, the admission, and fifty outcomes");

let before = store.fingerprint();
let replaced = store.compact();
assert_eq!(replaced, 53);
assert_eq!(store.events().len(), 2);
assert_eq!(store.fingerprint(), before, "compaction changes the log, not the store");
assert_eq!(Store::replay(store.events())?.fingerprint(), before, "and a checkpoint replays");
# Ok::<(), Box<dyn std::error::Error>>(())
```

A checkpoint does not move the clock. Events recorded after it continue from
where the clock was, and replaying the compacted log reproduces the store
exactly. Compacting an already compacted store changes nothing.

## Concurrency

A store is not internally synchronised, and does not need to be: it is
`Send` and `Sync` like any other Rust value, so a program with several
threads puts the store behind the lock it would use for any other shared
state. Because every operation is synchronous and takes microseconds, a
`Mutex<Store<P>>` is enough for most services. The store's determinism also
means two threads that apply the same events in the same order build the same
store, which makes it safe to rebuild a store on a different thread from a
saved log.

## What the log is for

Beyond persistence, the log is the record of how a decision came to be made.
`Store::events` returns it in order; with `serde` it can be shipped to
wherever your audit lives. An admission event names the agent that proposed
the tile and the tiles it claims to beat; an outcome event names the tile and
whether it worked. If a router starts sending traffic to a model nobody
expected, the log says which outcomes moved it.
