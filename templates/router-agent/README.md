# router-agent

A starting point for a model router built on [`servo-mind`](https://github.com/SuperInstance/servo-mind-rs).
It learns which model to use for each kind of task from whether the output
was accepted, moves traffic away from a provider that degrades, and tries it
again after it recovers.

## Use it

1. Copy this directory into your project and point the dependency at the
   published crate:

   ```toml
   [dependencies]
   servo-mind = "0.2"
   ```

2. Replace `Model` in `src/lib.rs` with your catalog, and set `seed_phase`
   in `Router::new` to the catalog's size.
3. Call `Router::add_task` once per kind of task.
4. For each request, call `Router::serve` with a closure that grades the
   output. The closure is where you call the model.
5. Run the tests: `cargo test`.

## What is already wired in

* A servo whose retention range is capped so the store re-ranks on roughly
  its last hundred requests.
* A cooldown: a model the sweep discredited stays out of the catalog for 500
  requests, so a rediscovery's clean record does not hand it the traffic back
  at once.
* The store's `Uncontested` blind spots are answered from the catalog, so a
  job is never down to one model for long.

See `examples/router.rs` in the servo-mind repository for a longer program
that prints what it learned, and `book/` for the tutorial this template
follows.
