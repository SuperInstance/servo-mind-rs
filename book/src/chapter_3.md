# The loop: choose, act, record

A program built on `servo-mind` runs one loop:

```text
choose a tile  ->  use it  ->  record the outcome  ->  housekeeping
```

The first three steps happen on every request. Housekeeping happens every so
often: the store looks at its recent outcomes, adjusts its own parameters,
and sweeps.

## Choosing

`Store::choose` returns the tile to use. Almost always it is the strongest
active tile for the job in the room. With probability `explore_rate`, five
percent by default, it is a uniformly random active tile instead. The
exploration is what lets the store find out that an alternative has become
better; without it, a store would keep its first favourite until the sweep
removed it.

```rust
use servo_mind::{Candidate, Params, Rng, Store};

let mut store = Store::new(Params::default())?;
let root = store.root_scope();
let router = store.agent("router");
for model in ["frontier", "mid", "small"] {
    store.admit(Candidate::new("summarize", root, router, model))?;
}

let mut rng = Rng::seed(1);
let chosen = store.choose("summarize", root, &mut rng).ok_or("the job has tiles")?;
assert_eq!(chosen.job(), "summarize");
# Ok::<(), Box<dyn std::error::Error>>(())
```

`Rng` is the crate's own small generator. It is seeded, so the same store in
the same situation with the same seed makes the same choices. You can keep
one `Rng` for the life of the program and pass it to every call.

The return value is a reference into the store. Copy out what you need
before recording an outcome, which takes the store mutably:

```rust
use servo_mind::{Candidate, Params, Rng, Store};

let mut store = Store::new(Params::default())?;
let root = store.root_scope();
let router = store.agent("router");
for model in ["frontier", "mid", "small"] {
    store.admit(Candidate::new("summarize", root, router, model))?;
}
let mut rng = Rng::seed(1);

let (id, model) = match store.choose("summarize", root, &mut rng) {
    Some(tile) => (tile.id(), *tile.payload()),
    None => return Ok(()), // nothing active does the job; see below
};
let accepted = model != "small"; // stand-in for calling the model and grading the output
store.record_outcome(id, accepted)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

When `choose` returns `None`, no active tile does the job. That happens on a
brand-new store, and after the sweep has taken a job's last tile. Your
program knows its own catalog; re-admit it, and choose again, so that
whatever serves the request is a tile whose outcome will be recorded.

## Housekeeping and the servo

The servo reads the store's recent outcomes and adjusts two parameters:
`retention`, how fast evidence evaporates, and `explore_rate`. A store whose
recent outcomes are mostly failures forgets faster; one that is doing well
keeps evidence longer. A store whose success rate has just dropped explores
more. It only moves a parameter at an epoch boundary, which is once per
`Servo::cycle`, and it sweeps.

```rust
use servo_mind::{Candidate, FeedbackProcessor, Params, Servo, Store};

let mut store = Store::new(Params::default())?;
let root = store.root_scope();
let router = store.agent("router");
let tile = store.admit(Candidate::new("summarize", root, router, "mid"))?.id().ok_or("admitted")?;
for _ in 0..60 {
    store.record_outcome(tile, false)?; // the model has started failing
}

// The servo's retention range is how fast the store is willing to change
// its mind. This one caps retention at the default, so a healthy store does
// not build up a record so deep that it re-ranks slowly.
let mut servo = Servo::new(FeedbackProcessor::default().with_retention_range([0.95, 0.99]));
let report = servo.cycle(&mut store)?;
assert!(report.swept.len() == 1, "the failing tile was removed: {:?}", report.swept);
assert_eq!(store.choose("summarize", root, &mut servo_mind::Rng::seed(0)), None, "and nothing is left for the job");
# Ok::<(), Box<dyn std::error::Error>>(())
```

How often to run housekeeping depends on traffic. Every fifty to a hundred
requests is a reasonable start. The simulations in `docs/RESULTS.md` run it
every fifty.

## Keeping a job from becoming a monopoly

The sweep removes tiles that are not being used, so sooner or later every job
is down to the one tile that is being used. When that tile stops working
there is nothing to fall back on. The store cannot invent an alternative, but
it reports the situation: `Store::blind_spots` lists a job with exactly one
active tile as `ProbeTarget::Uncontested`. Answer it from your catalog.

```rust
use servo_mind::{Candidate, Params, ProbeTarget, Store};

let mut store = Store::new(Params::default())?;
let root = store.root_scope();
let router = store.agent("router");
let mid = store.admit(Candidate::new("summarize", root, router, "mid"))?.id().ok_or("admitted")?;

let uncontested: Vec<_> = store
    .blind_spots()
    .into_iter()
    .filter_map(|spot| match spot.target {
        ProbeTarget::Uncontested { job, scope } => Some((job, scope)),
        _ => None,
    })
    .collect();
assert_eq!(uncontested.len(), 1, "the job has one way of being done");
for (job, scope) in uncontested {
    store.admit(Candidate::new(&job, scope, router, "frontier"))?;
}
assert_eq!(store.candidates("summarize", root).len(), 2);
# Ok::<(), Box<dyn std::error::Error>>(())
```

One caution from the router example. When the sweep discredits a tile and
your catalog re-admits it at once, the gate treats that as a rediscovery and
gives it a clean record, so your program hands it the traffic straight back.
Keep a tile the sweep just discredited out of your catalog for a while. The
`CycleReport` from `Servo::cycle` says which tiles were discredited.
