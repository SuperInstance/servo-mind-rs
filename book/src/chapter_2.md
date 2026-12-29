# A first store

A store holds tiles. Each tile has a job, a room, an agent that produced it,
and a payload. The payload is yours: a model name, a procedure, a struct.
Here the payload is the text of a greeting.

```rust
use servo_mind::{Candidate, Params, Store};

// An empty store. The default parameters are always valid.
let mut store = Store::new(Params::default())?;

// Every store has a root room.
let root = store.root_scope();

// An agent is a name to attach tiles to. Asking twice gives the same agent.
let greeter = store.agent("greeter");

// A candidate is a claim: "here is one way to do the job `greet`".
let hello = Candidate::new("greet", root, greeter, "hello");
let admitted = store.admit(hello)?;
assert!(admitted.is_admitted());
let hello = admitted.id().ok_or("admitted")?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

## The gate

Not every claim gets in. The gate admits a tile only if it does one of three
things: fills a job that has no tile yet, arrives while the job is still
being stocked, or names the tile it replaces.

```rust
use servo_mind::{Candidate, Params, Rejection, Store};

let mut store = Store::new(Params::default())?;
let root = store.root_scope();
let a = store.agent("a");

let hello = store.admit(Candidate::new("greet", root, a, "hello"))?.id().ok_or("admitted")?;

// Another greeting for the same job, without saying what it replaces.
// The job already has a tile, and the seed phase is three tiles per job,
// so this one is still admitted...
let mut store = Store::new(Params { seed_phase: 1, ..Params::default() })?;
let root = store.root_scope();
let a = store.agent("a");
let hello = store.admit(Candidate::new("greet", root, a, "hello"))?.id().ok_or("admitted")?;
let vague = store.admit(Candidate::new("greet", root, a, "something else"))?;
assert_eq!(vague.rejection(), Some(&Rejection::NoDisproof));

// ...and a greeting that says which tile it beats is admitted.
let warm = Candidate::new("greet", root, a, "warm hello").falsifies([hello]);
assert!(store.admit(warm)?.is_admitted());
# Ok::<(), Box<dyn std::error::Error>>(())
```

The rule is deliberate. A store where any claim could be added next to the
existing one would be a pile, not a ranking; nothing would ever be replaced.
Forcing a new claim to name what it beats keeps one job to a handful of
genuine alternatives. If your program has a catalog of alternatives that are
options rather than replacements, raise `seed_phase` to the catalog's size:
the first `seed_phase` tiles for each job are admitted without a disproof.

## Recording what happened

A tile with no evidence is neutral. It becomes strong or weak by being used.
Recording an outcome is the one thing your program must do for the store to
learn anything.

```rust
use servo_mind::{Candidate, Params, Store};

let mut store = Store::new(Params::default())?;
let root = store.root_scope();
let a = store.agent("a");
let hello = store.admit(Candidate::new("greet", root, a, "hello"))?.id().ok_or("admitted")?;

// It worked three times and failed once.
for success in [true, true, false, true] {
    store.record_outcome(hello, success)?;
}

let tile = store.get(hello).ok_or("tile")?;
assert_eq!((tile.wins(), tile.losses()), (3, 1));
assert!(tile.strength(store.params().retention, store.now()) > 0.5, "a working tile is strong");
# Ok::<(), Box<dyn std::error::Error>>(())
```

`wins` and `losses` are the raw counts and never change. `strength` is what
the store ranks by: the success rate of the tile's *recent* outcomes. Each
outcome deposits one unit of evidence and every tick evaporates one percent
of it, so strength is an average over roughly the last hundred outcomes. A
tile that worked for a thousand uses and then fails loses rank within about
a hundred and fifty failures, however long its history was.

## The sweep

The sweep removes tiles that have gone stale or been discredited. A stale
tile is one nobody has used for long enough that its evidence has faded; a
discredited tile is one whose record shows it does not work. Tiles removed by
the sweep stay in the store as tombstones, which is what lets the gate
recognise the same idea when it is tried again later.

```rust
use servo_mind::{Candidate, Params, Store};

let mut store = Store::new(Params::default())?;
let root = store.root_scope();
let a = store.agent("a");
let hello = store.admit(Candidate::new("greet", root, a, "hello"))?.id().ok_or("admitted")?;

// Time passes without the tile being used. At the default retention, an
// untried tile is forgotten after about 69 ticks.
store.advance(100);
let swept = store.sweep();
assert_eq!(swept.len(), 1);

// Trying the same idea again is a rediscovery: admitted with a clean record.
let again = store.admit(Candidate::new("greet", root, a, "hello"))?;
assert!(again.is_admitted());
# Ok::<(), Box<dyn std::error::Error>>(())
```

Calling `advance` is how your program says time passed. The clock also moves
by itself: every event is a tick. A program that records outcomes on every
request does not need to call `advance` at all. One that sits idle between
bursts of work should call it for the idle time, or nothing will ever be
forgotten while it waits.
