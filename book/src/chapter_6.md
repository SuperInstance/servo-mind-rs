# Fleets

One agent's discoveries are worth more when the others can start from them.
`Store::export` packs a tile into a `TileBundle`: its job, its room as a path
of names, its payload, who found it, its record, and its lineage. Another
store offers the bundle to its own gate with `Store::import`.

```rust
use servo_mind::{Candidate, ImportOutcome, Params, Store};

// Every store in a fleet needs its own node_id so the lineages it derives
// for its own discoveries are distinct.
let mut scout = Store::new(Params { node_id: 1, ..Params::default() })?;
let mut worker = Store::new(Params { node_id: 2, ..Params::default() })?;

let kitchen = scout.scope("kitchen", scout.root_scope())?;
let finder = scout.agent("finder");
let tile = scout.admit(Candidate::new("fire-extinguisher", kitchen, finder, "powder"))?.id().ok_or("admitted")?;
for _ in 0..20 {
    scout.record_outcome(tile, true)?;
}

// The worker has never heard of the kitchen. The import creates it.
let bundle = scout.export(tile)?;
match worker.import(bundle)? {
    ImportOutcome::Adopted { id, .. } => {
        let adopted = worker.get(id).ok_or("adopted")?;
        assert_eq!(adopted.wins(), 20, "the finder's record came along");
        assert_eq!(worker.scope_path(adopted.scope())?, ["kitchen"]);
        assert_eq!(worker.agent_name(adopted.origin())?, "finder@1", "and it knows who found it");
    }
    other => panic!("expected a vacancy: {other:?}"),
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

## What the importer does

The importer does not trust the bundle, and does not ignore it. It resolves
the room, registers the foreign agent under a name that includes its home
store, and hands the bundle to the same gate every claim goes through. Three
things can happen:

* **Adopted.** The bundle fills a vacancy, arrives during the job's seed
  phase, or rediscovers a tile the sweep had removed. The tile is created
  with the bundle's record. That is the point of exchange: the importer
  starts with the finder's evidence instead of from nothing.
* **Restated.** An active tile in the importing store already says exactly
  this. Nothing changes. A bundle's record is never added to a tile the store
  already has, because a copy is not evidence: another store's wins were
  earned in another store's world.
* **Rejected.** The job has an active tile with different content and the
  bundle does not say it beats it. The gate's rejection is returned as is.

```rust
use servo_mind::{Candidate, ImportOutcome, Params, Store};

let mut scout = Store::new(Params { node_id: 1, ..Params::default() })?;
let mut worker = Store::new(Params { node_id: 2, ..Params::default() })?;
let finder = scout.agent("finder");
let tile = scout.admit(Candidate::new("deploy", scout.root_scope(), finder, "blue-green"))?.id().ok_or("admitted")?;
let local = worker.agent("local");
let mine = worker.admit(Candidate::new("deploy", worker.root_scope(), local, "blue-green"))?.id().ok_or("admitted")?;

// The worker already has this idea, so its own record stands.
assert_eq!(worker.import(scout.export(tile)?)?, ImportOutcome::Restated { id: mine });
assert_eq!(worker.get(mine).ok_or("tile")?.wins(), 0);
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Lineage and convergence

A bundle carries its tile's lineage: an identifier derived when the tile was
first admitted, from the store's `node_id` and the tile's content. Copies
keep it. So a thousand agents that all received one tile from one agent hold
one lineage, not a thousand.

That is what lets `Convergence` answer a question a vote cannot: has this
idea been found *independently* more than once? A vote counts copies, and a
thousand copies of a wrong idea beat two independent discoveries of a right
one. Convergence counts lineages.

```rust
use servo_mind::{AgentId, Convergence, Lineage, Subject};

let subject = Subject::of("blue-green");
let mut fleet = Convergence::new(2, 0.5)?;

// Three agents hold the idea. Two found it; one received it from the first.
fleet.observe(subject, AgentId::from_raw(0), Lineage::new(10), 1);
fleet.observe(subject, AgentId::from_raw(1), Lineage::new(11), 1);
fleet.observe(subject, AgentId::from_raw(2), Lineage::new(10), 1);

let report = fleet.report(subject);
assert_eq!(fleet.observations(subject), 3, "a vote would count three");
assert_eq!(report.independent, 2, "but only two lineages");
assert!(report.converged);
# Ok::<(), Box<dyn std::error::Error>>(())
```

`Convergence::new(min_independent, min_agreement)` sets the bar: at least
`min_independent` lineages, holding at least `min_agreement` of the weight,
must agree on the same claim. One independent discovery never converges, no
matter how many times it is copied. That is deliberate; an application that
needs an answer from a single source will not get it from a vote of copies
either, however confident the vote looks.

## Exchanging tiles in practice

`examples/fleet_exchange.rs` runs three agents that pass their strongest
tiles to a neighbour every hundred requests. With a two-model catalog the
head start is small, because an agent learns a two-way choice from nothing in
a few dozen requests anyway. Exchange pays when that is not true: a large
catalog, expensive failures, or a discovery that took many failures to find.
