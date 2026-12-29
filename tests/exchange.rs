//! Tile exchange between stores.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{
    AgentId, Candidate, Convergence, ImportOutcome, Lineage, Params, Path, Rejection, Store,
    Subject, TileBundle,
};
use {criterion as _, proptest as _, serde_json as _};

fn store(node: u64) -> Store<String> {
    Store::new(Params {
        node_id: node,
        seed_phase: 0,
        ..Params::default()
    })
    .expect("valid")
}

/// A store that has learned one tile well.
fn scout() -> (Store<String>, servo_mind::TileId) {
    let mut store = store(1);
    let kitchen = store.scope("kitchen", store.root_scope()).expect("root");
    let finder = store.agent("finder");
    let tile = store
        .admit(Candidate::new(
            "extinguisher",
            kitchen,
            finder,
            "powder".to_owned(),
        ))
        .expect("ids")
        .id()
        .expect("admitted");
    for _ in 0..20 {
        store.record_outcome(tile, true).expect("active");
    }
    for _ in 0..5 {
        store.record_outcome(tile, false).expect("active");
    }
    (store, tile)
}

#[test]
fn a_bundle_carries_everything_an_importer_needs() {
    let (store, tile) = scout();
    let bundle = store.export(tile).expect("tile exists");
    assert_eq!(bundle.job, "extinguisher");
    assert_eq!(bundle.scope, ["kitchen"]);
    assert_eq!(bundle.payload, "powder");
    assert_eq!(bundle.origin, "finder");
    assert_eq!(bundle.node, 1);
    assert_eq!((bundle.wins, bundle.losses), (20, 5));
    assert_eq!(bundle.lineage, store.get(tile).unwrap().lineage());
    assert_eq!(
        store.export(servo_mind::TileId::from_raw(99)),
        Err(servo_mind::Error::UnknownTile {
            id: servo_mind::TileId::from_raw(99)
        })
    );
}

#[test]
fn importing_into_an_empty_store_creates_the_room_and_adopts_the_record() {
    let (scout, tile) = scout();
    let mut worker = store(2);
    let outcome = worker
        .import(scout.export(tile).expect("tile"))
        .expect("valid bundle");
    let ImportOutcome::Adopted { id, path } = outcome else {
        panic!("expected adoption, got {outcome:?}");
    };
    assert!(matches!(path, Path::Vacancy));
    let adopted = worker.get(id).expect("adopted");
    assert_eq!(
        (adopted.wins(), adopted.losses()),
        (20, 5),
        "the record came along"
    );
    assert_eq!(
        worker.scope_path(adopted.scope()).expect("scope"),
        ["kitchen"]
    );
    assert_eq!(
        worker.agent_name(adopted.origin()).expect("agent"),
        "finder@1"
    );
    assert_eq!(
        adopted.lineage(),
        scout.get(tile).unwrap().lineage(),
        "the lineage travels"
    );
    assert_eq!(
        worker.recent_outcomes().count(),
        0,
        "foreign evidence is not a local outcome"
    );
    assert_eq!(
        worker
            .best("extinguisher", adopted.scope())
            .map(servo_mind::Tile::id),
        Some(id)
    );
}

#[test]
fn importing_a_restatement_leaves_the_local_tile_alone() {
    let (scout_store, tile) = scout();
    let mut worker = store(2);
    let kitchen = worker.scope("kitchen", worker.root_scope()).expect("root");
    let local_agent = worker.agent("local");
    let local = worker
        .admit(Candidate::new(
            "extinguisher",
            kitchen,
            local_agent,
            "powder".to_owned(),
        ))
        .expect("ids")
        .id()
        .expect("admitted");
    for _ in 0..3 {
        worker.record_outcome(local, true).expect("active");
    }

    // The scout's 20 wins were earned in the scout's world. A copy is not
    // evidence: the local tile keeps the record this store earned.
    let outcome = worker
        .import(scout_store.export(tile).expect("tile"))
        .expect("valid bundle");
    assert_eq!(
        outcome,
        ImportOutcome::Restated { id: local },
        "the local tile is kept"
    );
    let kept = worker.get(local).unwrap();
    assert_eq!(
        (kept.wins(), kept.losses()),
        (3, 0),
        "and its record is unchanged"
    );
    assert_eq!(
        kept.origin(),
        local_agent,
        "the local tile keeps its own origin"
    );
    assert_eq!(worker.active_count(), 1);
}

#[test]
fn a_bundle_that_fills_a_vacancy_after_the_sweep_brings_its_record() {
    let (scout_store, tile) = scout();
    let mut worker = store(2);
    let kitchen = worker.scope("kitchen", worker.root_scope()).expect("root");
    let local_agent = worker.agent("local");
    let local = worker
        .admit(Candidate::new(
            "extinguisher",
            kitchen,
            local_agent,
            "powder".to_owned(),
        ))
        .expect("ids")
        .id()
        .expect("admitted");
    worker.advance(200);
    assert_eq!(worker.sweep().len(), 1, "unused, the local tile went stale");
    assert!(!worker.get(local).unwrap().is_active());

    // With nothing active here, the bundle's record is what the importer
    // starts from: that is the point of exchange.
    let outcome = worker
        .import(scout_store.export(tile).expect("tile"))
        .expect("valid bundle");
    assert!(
        matches!(outcome, ImportOutcome::Adopted { path: Path::Rediscovered { predecessor }, .. } if predecessor == local)
    );
    let adopted = worker.get(outcome.tile().expect("a tile")).unwrap();
    assert_eq!((adopted.wins(), adopted.losses()), (20, 5));
}

#[test]
fn a_foreign_tile_cannot_displace_a_local_competitor_without_disproving_it() {
    let (scout, tile) = scout();
    let mut worker = store(2);
    let kitchen = worker.scope("kitchen", worker.root_scope()).expect("root");
    let local_agent = worker.agent("local");
    worker
        .admit(Candidate::new(
            "extinguisher",
            kitchen,
            local_agent,
            "water".to_owned(),
        ))
        .expect("ids");

    let outcome = worker
        .import(scout.export(tile).expect("tile"))
        .expect("valid bundle");
    assert!(matches!(
        outcome,
        ImportOutcome::Rejected(Rejection::NoDisproof)
    ));
    assert_eq!(worker.active_count(), 1, "nothing changed");
    assert_eq!(
        worker
            .best("extinguisher", kitchen)
            .map(|tile| tile.payload().clone()),
        Some("water".to_owned())
    );
}

#[test]
fn an_imported_tile_that_fills_a_vacancy_after_a_sweep_is_a_rediscovery() {
    let mut worker = store(2);
    let root = worker.root_scope();
    let a = worker.agent("local");
    let old = worker
        .admit(Candidate::new("job", root, a, "x".to_owned()))
        .expect("ids")
        .id()
        .expect("admitted");
    for _ in 0..6 {
        worker.record_outcome(old, false).expect("active");
    }
    worker.sweep();

    let bundle = TileBundle {
        job: "job".to_owned(),
        scope: Vec::new(),
        payload: "x".to_owned(),
        origin: "elsewhere".to_owned(),
        node: 9,
        lineage: Lineage::new(77),
        wins: 4,
        losses: 0,
        pinned: false,
    };
    let outcome = worker.import(bundle).expect("valid");
    assert!(
        matches!(outcome, ImportOutcome::Adopted { path: Path::Rediscovered { predecessor }, .. } if predecessor == old)
    );
}

#[test]
fn a_pinned_bundle_stays_pinned() {
    let mut scout_store = store(1);
    let root = scout_store.root_scope();
    let a = scout_store.agent("a");
    let tile = scout_store
        .admit(Candidate::new("job", root, a, "keep".to_owned()).pin())
        .expect("ids")
        .id()
        .expect("admitted");
    let mut worker = store(2);
    let outcome = worker
        .import(scout_store.export(tile).expect("tile"))
        .expect("valid");
    assert!(
        worker
            .get(outcome.tile().expect("a tile"))
            .unwrap()
            .pinned()
    );
}

#[test]
fn copies_keep_the_original_lineage_and_convergence_can_see_that() {
    let (scout_store, tile) = scout();
    let mut first = store(2);
    let mut second = store(3);
    let lineage = scout_store.get(tile).unwrap().lineage();

    // scout -> first -> second: a copy of a copy.
    let into_first = first
        .import(scout_store.export(tile).expect("tile"))
        .expect("valid")
        .tile()
        .expect("adopted");
    let into_second = second
        .import(first.export(into_first).expect("tile"))
        .expect("valid")
        .tile()
        .expect("adopted");
    assert_eq!(second.get(into_second).unwrap().lineage(), lineage);
    assert_eq!(
        second
            .agent_name(second.get(into_second).unwrap().origin())
            .expect("agent"),
        "finder@1",
        "the original finder, not the middleman"
    );

    // Three stores hold the tile and a convergence tracker counts one lineage.
    let subject = Subject::of("extinguisher");
    let mut fleet = Convergence::new(2, 0.5).expect("valid");
    for (node, store, tile) in [
        (0_u64, &scout_store, tile),
        (1, &first, into_first),
        (2, &second, into_second),
    ] {
        fleet.observe(
            subject,
            AgentId::from_raw(node),
            store.get(tile).unwrap().lineage(),
            1,
        );
    }
    let report = fleet.report(subject);
    assert_eq!(report.independent, 1);
    assert!(!report.converged);
    assert_eq!(fleet.observations(subject), 3, "a vote would count three");
}

#[test]
fn stores_with_different_node_ids_derive_different_lineages() {
    let mut a = store(1);
    let mut b = store(2);
    let tile = |store: &mut Store<String>| {
        let root = store.root_scope();
        let agent = store.agent("same-name");
        store
            .admit(Candidate::new(
                "same-job",
                root,
                agent,
                "same-payload".to_owned(),
            ))
            .expect("ids")
            .id()
            .expect("admitted")
    };
    let (ta, tb) = (tile(&mut a), tile(&mut b));
    assert_ne!(a.get(ta).unwrap().lineage(), b.get(tb).unwrap().lineage());

    // Two independent discoveries of the same thing are two lineages: that is
    // what convergence is for.
    let mut fleet = Convergence::new(2, 0.5).expect("valid");
    let subject = Subject::of("same-payload");
    fleet.observe(
        subject,
        AgentId::from_raw(0),
        a.get(ta).unwrap().lineage(),
        1,
    );
    fleet.observe(
        subject,
        AgentId::from_raw(1),
        b.get(tb).unwrap().lineage(),
        1,
    );
    assert!(fleet.report(subject).converged);
}

#[test]
fn an_exported_bundle_round_trips_through_import_and_export() {
    let (scout_store, tile) = scout();
    let bundle = scout_store.export(tile).expect("tile");
    let mut worker = store(2);
    let id = worker
        .import(bundle.clone())
        .expect("valid")
        .tile()
        .expect("adopted");
    let again = worker.export(id).expect("tile");
    assert_eq!(again.job, bundle.job);
    assert_eq!(again.scope, bundle.scope);
    assert_eq!(again.payload, bundle.payload);
    assert_eq!(again.lineage, bundle.lineage);
    assert_eq!((again.wins, again.losses), (bundle.wins, bundle.losses));
    assert_eq!(
        again.origin, "finder",
        "a re-export still names the original finder"
    );
    assert_eq!(again.node, 1, "in its home store");
}
