//! End-to-end scenarios: the shapes of program this crate is for, in miniature.
//!
//! Each scenario is a deployment pattern from the tutorial, reduced to what
//! a test can check.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{
    Candidate, Convergence, FeedbackProcessor, ImportOutcome, Params, ProbeTarget, Rng, Servo,
    Store, TileId,
};
use {criterion as _, proptest as _, serde_json as _};

/// The model's tile, re-admitted if the sweep has taken it.
fn id(
    store: &mut Store<&'static str>,
    root: servo_mind::ScopeId,
    router: servo_mind::AgentId,
    model: &'static str,
) -> TileId {
    let present = store
        .candidates("summarize", root)
        .into_iter()
        .find(|tile| *tile.payload() == model)
        .map(servo_mind::Tile::id);
    present.unwrap_or_else(|| {
        store
            .admit(Candidate::new("summarize", root, router, model))
            .expect("ids")
            .id()
            .expect("a swept model is rediscovered")
    })
}

/// A model router: two models for one task, one of which later degrades.
#[test]
fn a_router_moves_its_traffic_when_a_model_degrades() {
    let mut store = Store::<&'static str>::new(Params::default()).expect("valid");
    let root = store.root_scope();
    let router = store.agent("router");
    for model in ["frontier", "mid"] {
        store
            .admit(Candidate::new("summarize", root, router, model))
            .expect("ids");
    }
    let mut rng = Rng::seed(5);
    let mut degraded = false;
    let mut since_degraded = 0;
    let mut switched_at = None;
    let mut servo = Servo::new(FeedbackProcessor::default().with_retention_range([0.95, 0.99]));
    for request in 0..2000 {
        if request == 1000 {
            degraded = true;
        }
        let chosen = match store.choose("summarize", root, &mut rng) {
            Some(tile) => tile.id(),
            None => id(&mut store, root, router, "mid"),
        };
        let model = *store.get(chosen).expect("tile").payload();
        let passed = !degraded || model == "mid";
        store.record_outcome(chosen, passed).expect("active");
        if degraded && model == "mid" && switched_at.is_none() {
            switched_at = Some(since_degraded);
        }
        if degraded {
            since_degraded += 1;
        }
        if request % 50 == 49 {
            servo.cycle(&mut store).expect("valid");
            // A job down to one model is an uncontested blind spot; answer it.
            let uncontested = store
                .blind_spots()
                .into_iter()
                .any(|spot| matches!(spot.target, ProbeTarget::Uncontested { ref job, .. } if job == "summarize"));
            if uncontested {
                store
                    .admit(Candidate::new("summarize", root, router, "frontier"))
                    .expect("ids");
            }
        }
    }
    let switched_at = switched_at.expect("the router moved to the model that still works");
    assert!(
        switched_at < 400,
        "it moved within 400 requests of the outage, took {switched_at}"
    );
    assert_eq!(
        store.best("summarize", root).expect("best").payload(),
        &"mid",
        "and it stayed there"
    );
}

/// A recipe store with a pinned seed recipe that nobody uses for a long time.
#[test]
fn a_pinned_recipe_survives_a_quiet_period_that_forgets_the_rest() {
    let mut store = Store::<String>::new(Params::default()).expect("valid");
    let kitchen = store.scope_from_names(&["work", "kitchen"]).expect("valid");
    let chef = store.agent("chef");
    let seed = store
        .admit(Candidate::new("boil-water", kitchen, chef, "salt first".to_owned()).pin())
        .expect("ids")
        .id()
        .expect("admitted");
    let tried = store
        .admit(Candidate::new(
            "boil-water",
            kitchen,
            chef,
            "cold start".to_owned(),
        ))
        .expect("ids")
        .id()
        .expect("admitted");
    store.record_outcome(tried, true).expect("active");

    // A month of idleness, in ticks.
    store.advance(1_000);
    let swept = store.sweep();
    assert_eq!(swept.len(), 1, "only the unpinned tile is forgotten");
    assert_eq!(swept.removed().next(), Some(&tried));
    assert!(store.get(seed).expect("seed").is_active());
    assert!(store.get(seed).expect("seed").pinned());
}

/// Two agents that find the same recipe independently, and a third that
/// receives it from one of them.
#[test]
fn a_fleet_counts_independent_discoveries_not_copies() {
    let mut finder_a = Store::<String>::new(Params {
        node_id: 1,
        ..Params::default()
    })
    .expect("valid");
    let mut finder_b = Store::<String>::new(Params {
        node_id: 2,
        ..Params::default()
    })
    .expect("valid");
    let mut copy = Store::<String>::new(Params {
        node_id: 3,
        ..Params::default()
    })
    .expect("valid");
    let recipe = |store: &mut Store<String>| {
        let kitchen = store.scope_from_names(&["work", "kitchen"]).expect("valid");
        let chef = store.agent("chef");
        let tile = store
            .admit(Candidate::new(
                "boil-water",
                kitchen,
                chef,
                "salt first".to_owned(),
            ))
            .expect("ids")
            .id()
            .expect("admitted");
        for _ in 0..20 {
            store.record_outcome(tile, true).expect("active");
        }
        tile
    };
    let (a, b) = (recipe(&mut finder_a), recipe(&mut finder_b));
    let bundle = finder_a.export(a).expect("tile");
    let ImportOutcome::Adopted { id: c, .. } = copy.import(bundle).expect("valid") else {
        panic!("a copy is adopted into an empty store");
    };

    let subject = servo_mind::Subject::of("salt first");
    let mut fleet = Convergence::new(2, 0.5).expect("valid");
    fleet.observe(
        subject,
        servo_mind::AgentId::from_raw(0),
        finder_a.get(a).expect("tile").lineage(),
        1,
    );
    fleet.observe(
        subject,
        servo_mind::AgentId::from_raw(1),
        finder_b.get(b).expect("tile").lineage(),
        1,
    );
    fleet.observe(
        subject,
        servo_mind::AgentId::from_raw(2),
        copy.get(c).expect("tile").lineage(),
        1,
    );
    let report = fleet.report(subject);
    assert_eq!(fleet.observations(subject), 3, "a vote would count three");
    assert_eq!(report.independent, 2, "but only two agents found it");
    assert!(report.converged);
    assert_eq!(
        copy.agent_name(copy.get(c).expect("tile").origin())
            .expect("agent"),
        "chef@1",
        "the copy knows who found it"
    );
}

/// A long-lived store: many tiles, many outcomes, periodic sweeps, and a
/// compaction that everything afterwards still agrees with.
#[test]
fn a_long_run_stays_consistent_through_sweeps_and_a_checkpoint() {
    let mut store = Store::<u32>::new(Params::default()).expect("valid");
    let root = store.root_scope();
    let worker = store.agent("worker");
    let mut rng = Rng::seed(17);
    let mut ids = Vec::new();
    for job in 0..200 {
        let mut previous = None;
        for variant in 0..3_u32 {
            // After the seed phase a new tile has to name the tile it replaces.
            let candidate = Candidate::new(format!("job-{job}"), root, worker, variant);
            let candidate = previous.map_or(candidate.clone(), |previous| {
                candidate.falsifies([previous])
            });
            let admitted = store.admit(candidate).expect("ids").id().expect("admitted");
            previous = Some(admitted);
            ids.push(admitted);
        }
    }
    for round in 0..20 {
        for tile in &ids {
            // Outcomes may be recorded for superseded tiles, not for swept ones.
            if store.get(*tile).is_some_and(servo_mind::Tile::is_active) {
                let success = rng.next_f64() < 0.7;
                store.record_outcome(*tile, success).expect("active");
            }
        }
        store.advance(10);
        let swept = store.sweep();
        assert!(swept.len() <= ids.len());
        // Whatever was swept and is still worth having is rediscovered cleanly.
        for tile in swept.stale() {
            let payload = *store.get(*tile).expect("tombstone").payload();
            let job = store.get(*tile).expect("tombstone").job().to_owned();
            store
                .admit(Candidate::new(&job, root, worker, payload))
                .expect("ids");
        }
        if round == 10 {
            store.compact();
        }
    }
    assert!(
        store.len() >= 600,
        "swept tiles stay as tombstones: {}",
        store.len()
    );
    let fingerprint = store.fingerprint();
    let rebuilt = Store::replay(store.events()).expect("replays");
    assert_eq!(rebuilt.fingerprint(), fingerprint);
    assert_eq!(rebuilt.summary(), store.summary());
    assert_eq!(rebuilt.summary().events as usize, store.events().len());
}

/// A day of traffic for a busy store, run only on request.
#[test]
#[ignore = "a scale check: about ten seconds"]
fn a_hundred_thousand_tiles_can_be_admitted_swept_and_replayed() {
    let mut store = Store::<u32>::new(Params {
        seed_phase: 10,
        ..Params::default()
    })
    .expect("valid");
    let root = store.root_scope();
    let worker = store.agent("worker");
    for job in 0..10_000 {
        for variant in 0..10_u32 {
            store
                .admit(Candidate::new(format!("job-{job}"), root, worker, variant))
                .expect("ids");
        }
    }
    assert_eq!(store.len(), 100_000);
    store.advance(1_000);
    assert!(!store.sweep().is_empty(), "an unused catalog is forgotten");
    let fingerprint = store.fingerprint();
    assert_eq!(
        Store::replay(store.events())
            .expect("replays")
            .fingerprint(),
        fingerprint
    );
    let events = store.events().len();
    assert_eq!(store.compact(), events);
    assert_eq!(store.events().len(), 2);
    assert_eq!(store.fingerprint(), fingerprint);
}

/// A store can be shared between threads behind the usual locks.
#[test]
fn a_store_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Store<String>>();
    assert_send_sync::<servo_mind::Event<String>>();
    assert_send_sync::<servo_mind::TileBundle<String>>();
    assert_send_sync::<servo_mind::Servo>();
}

/// Re-exporting a tile names the agent that found it, through any number of
/// intermediaries.
#[test]
fn a_recipe_keeps_its_finder_through_a_chain_of_relays() {
    let mut nodes: Vec<Store<&'static str>> = (0..4)
        .map(|node| {
            Store::new(Params {
                node_id: node,
                ..Params::default()
            })
            .expect("valid")
        })
        .collect();
    let root = nodes[0].root_scope();
    let finder = nodes[0].agent("finder");
    let tile = nodes[0]
        .admit(Candidate::new("deploy", root, finder, "blue-green"))
        .expect("ids")
        .id()
        .expect("admitted");
    let mut carried = tile;
    let mut bundle = nodes[0].export(carried).expect("tile");
    for node in &mut nodes[1..] {
        let ImportOutcome::Adopted { id, .. } = node.import(bundle.clone()).expect("valid") else {
            panic!("each relay adopts into an empty store");
        };
        carried = id;
        bundle = node.export(carried).expect("tile");
    }
    assert_eq!(
        (bundle.origin.as_str(), bundle.node),
        ("finder", 0),
        "the last relay still reports the finder"
    );
    let last = nodes.last().expect("four nodes");
    assert_eq!(
        last.agent_name(last.get(carried).expect("tile").origin())
            .expect("agent"),
        "finder@0"
    );
}
