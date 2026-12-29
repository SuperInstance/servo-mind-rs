# Rooms

A room, called a scope in the API, is where a job lives. Rooms nest. The
same job in two rooms is two separate questions: the best way to add an
endpoint in one codebase may not be the best way in another, and the store
keeps their tiles and evidence apart.

```rust
use servo_mind::{Candidate, Params, Store};

let mut store = Store::new(Params::default())?;
// Rooms are addressed by name, from the root down. Missing rooms are created.
let api = store.scope_from_names(&["codebases", "acme-api"])?;
let cli = store.scope_from_names(&["codebases", "acme-cli"])?;
let coder = store.agent("coder");

// The same recipe, proposed in two rooms, is two tiles with two records.
store.admit(Candidate::new("add-endpoint", api, coder, "handler first"))?;
store.admit(Candidate::new("add-endpoint", cli, coder, "handler first"))?;
assert_eq!(store.scope_path(api)?, ["codebases", "acme-api"].map(String::from));
assert_eq!(store.scope_parent(api)?, Some(store.scope_from_names(&["codebases"])?), "its parent is the room above it");
# Ok::<(), Box<dyn std::error::Error>>(())
```

`scope_from_names` takes string literals; `scope_from_path` takes owned
strings, and is what tile bundles use when they travel between stores. Both
find an existing room or create the path to it.

## Reading a room

`Store::candidates` lists a job's active tiles in one room, strongest first.
`Store::active_in` lists every active tile in a room. `Store::tiles_in` also
includes the ones that have been superseded, retracted, or swept.

```rust
use servo_mind::{Candidate, Params, Store};

let mut store = Store::new(Params::default())?;
let api = store.scope_from_names(&["codebases", "acme-api"])?;
let coder = store.agent("coder");
let first = store.admit(Candidate::new("add-endpoint", api, coder, "handler first"))?.id().ok_or("admitted")?;
store.admit(Candidate::new("add-endpoint", api, coder, "test first").falsifies([first]))?;
store.admit(Candidate::new("fix-flaky-test", api, coder, "isolate, then bisect"))?;

// Two jobs, three tiles, two of them active.
assert_eq!(store.tiles_in(api).count(), 3);
assert_eq!(store.active_in(api).len(), 2);
assert_eq!(store.candidates("add-endpoint", api).len(), 1);
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Folding a room

A room's contents can be folded into a single tile that lives in the parent
room. The folded tile's job is the room's name, so from the outside the room
looks like one thing you can ask for by name; `Store::unfold` opens it
again. Folding is for rooms an agent is done working in but may come back
to.

```rust
use servo_mind::{Candidate, Params, Store};

let mut store = Store::new(Params::default())?;
let archive = store.scope_from_names(&["codebases", "legacy"])?;
let coder = store.agent("coder");
store.admit(Candidate::new("deploy", archive, coder, "run the old script"))?;

// Fold it: one tile, in the parent, carrying a payload of your choosing.
let handle = store.fold(archive, "the legacy codebase")?;
assert!(store.is_folded(archive).is_some());
assert_eq!(store.get(handle).ok_or("handle")?.job(), "legacy");

// Unfold it: the room's tiles are active again.
store.unfold(handle)?;
assert!(store.is_folded(archive).is_none());
assert_eq!(store.active_in(archive).len(), 1);
# Ok::<(), Box<dyn std::error::Error>>(())
```

A folded tile is a handle rather than a claim, so the sweep never removes
it, and it is never reported as a blind spot.

## Pinned tiles

A pinned tile is never swept. Pin a tile that must survive a quiet period:
a seed recipe, a fallback model, anything curated rather than learned. A
pinned tile still falls in rank when it fails; it just is not forgotten.

```rust
use servo_mind::{Candidate, Params, Store};

let mut store = Store::new(Params::default())?;
let root = store.root_scope();
let a = store.agent("a");
let seed = store.admit(Candidate::new("greet", root, a, "hello").pin())?.id().ok_or("admitted")?;

store.advance(1_000);
assert_eq!(store.sweep().len(), 0, "a pinned tile is never stale");
assert!(store.get(seed).ok_or("tile")?.pinned());
store.pin(seed, false)?;
store.advance(1_000);
assert_eq!(store.sweep().len(), 1, "unpinned, it is swept like any other");
# Ok::<(), Box<dyn std::error::Error>>(())
```

The recipe store in `examples/recipes.rs` pins every recipe in its catalog.
Without the pin, a recipe the sweep removed would come back as an untried
tile and be swept again before exploration had a chance to try it.
