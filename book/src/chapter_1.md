# What this is

An agent that does real work accumulates ideas about how to do it: which
model to use for a task, which procedure to follow, which prompt gets the
result. Most systems keep those ideas in a configuration file that somebody
edits by hand. `servo-mind` keeps them in a store that maintains itself:
ideas are admitted, tried, ranked by what happened when they were used, and
forgotten when they stop working.

The crate is a library with no dependencies and no clock of its own. It runs
anywhere Rust does, including `no_std`. It does not call a model, touch the
network, or read the wall clock. Your program does the work; the store
remembers what worked.

## The four words you need

The crate borrows its vocabulary from [servo-mind-theory](https://github.com/SuperInstance/servo-mind-theory),
which describes a colony of agents as a colony of ants. Everything in the
library maps onto four ideas:

* A **job** is something that needs doing: "summarize this document",
  "fix a flaky test". A job has a name.
* A **tile** is one way of doing a job: a model, a procedure, a prompt. A
  tile carries a payload, which is your data, and a record of what happened
  when it was used.
* A **room** (the API calls it a scope) is where a job lives: a project, a
  tenant, a codebase. The same job can be done differently in different
  rooms.
* **Evidence** is a tile's record. Every time a tile is used and the outcome
  recorded, the tile gains a unit of evidence; every tick, some of every
  tile's evidence evaporates. A tile that is used and works grows strong. A
  tile that is not used, or stops working, fades.

Around those four ideas sit two mechanisms that make the store maintain
itself. The **gate** decides which new tiles get in: a claim has to either
fill a job that has nothing, or say which existing tile it beats. The
**sweep** removes tiles whose evidence has evaporated or turned against them.

## What you build with it

Three shapes of program cover most uses:

* **A router.** For each kind of task, pick the model with the best record,
  record whether the output was accepted, and let the store re-route when a
  provider degrades. See `examples/router.rs`.
* **A recipe store.** For each kind of task in each codebase, keep the
  procedures an agent follows, ranked by whether their changes passed the
  tests. See `examples/recipes.rs`.
* **A fleet.** Several agents, each with its own store, passing tiles to one
  another so that one agent's discovery becomes every agent's starting
  point. See `examples/fleet_exchange.rs`.

## Install

```toml
[dependencies]
servo-mind = "0.2"
```

Turn on the `serde` feature if you want to save a store to disk or send a
tile to another process:

```toml
[dependencies]
servo-mind = { version = "0.2", features = ["serde"] }
```

The rest of this tutorial builds a small store, then a router, a few lines at
a time. Every code block compiles and runs; they are tested as part of the
crate's test suite.
