//! An import the gate turns away must leave the store exactly as it was.

//! The importer used to resolve the bundle's room and register the foreign agent
//! before the gate saw the bundle, so a bundle the gate refused still left
//! rooms and agents behind in the store and in the log.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{Candidate, ImportOutcome, Lineage, Params, Rejection, Store, TileBundle};
use {criterion as _, proptest as _, serde_json as _};

fn store(node: u64) -> Store<String> {
    Store::new(Params {
        node_id: node,
        seed_phase: 0,
        ..Params::default()
    })
    .expect("valid")
}

#[test]
fn a_restated_import_changes_nothing() {
    // A store that has learned one tile, well.
    let mut scout = store(1);
    let kitchen = scout
        .scope("kitchen", scout.root_scope())
        .expect("root exists");
    let finder = scout.agent("finder");
    let tile = scout
        .admit(Candidate::new(
            "extinguisher",
            kitchen,
            finder,
            "powder".to_owned(),
        ))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let bundle = scout.export(tile).expect("tile exists");

    // A store that already says exactly this, in the same room.
    let mut worker = store(2);
    let kitchen = worker
        .scope("kitchen", worker.root_scope())
        .expect("root exists");
    let local = worker.agent("local");
    worker
        .admit(Candidate::new(
            "extinguisher",
            kitchen,
            local,
            "powder".to_owned(),
        ))
        .expect("valid ids");

    let log = worker.events().len();
    let scopes = worker.scopes().count();
    let agents = worker.agent_count();

    let outcome = worker.import(bundle).expect("valid bundle");
    assert!(
        matches!(outcome, ImportOutcome::Restated { .. }),
        "the worker already says this: {outcome:?}"
    );

    assert_eq!(worker.events().len(), log, "a restatement logs nothing");
    assert_eq!(worker.scopes().count(), scopes, "and creates no room");
    assert_eq!(worker.agent_count(), agents, "and registers no agent");
}

#[test]
fn a_rejected_import_changes_nothing() {
    let mut scout = store(1);
    let root = scout.root_scope();
    let finder = scout.agent("finder");
    let tile = scout
        .admit(Candidate::new(
            "extinguisher",
            root,
            finder,
            "powder".to_owned(),
        ))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let bundle = scout.export(tile).expect("tile exists");

    // A store that has the job filled with something else, so the gate
    // turns the bundle away: it names no disproof.
    let mut worker = store(2);
    let root = worker.root_scope();
    let local = worker.agent("local");
    worker
        .admit(Candidate::new(
            "extinguisher",
            root,
            local,
            "water".to_owned(),
        ))
        .expect("valid ids");

    let log = worker.events().len();
    let scopes = worker.scopes().count();
    let agents = worker.agent_count();

    let outcome = worker.import(bundle).expect("valid bundle");
    assert!(
        matches!(outcome, ImportOutcome::Rejected(_)),
        "the bundle names no disproof: {outcome:?}"
    );

    assert_eq!(worker.events().len(), log, "a rejection logs nothing");
    assert_eq!(worker.scopes().count(), scopes, "and creates no room");
    assert_eq!(worker.agent_count(), agents, "and registers no agent");
}
#[test]
fn a_rejection_in_a_room_that_does_not_exist_creates_no_room() {
    // A bundle with no job name: the gate turns it away on sight. The room
    // it names does not exist here, so this is where a rejection would
    // otherwise leave a new scope behind.
    let bundle = TileBundle {
        job: String::new(),
        scope: vec!["attic".to_owned()],
        payload: "powder".to_owned(),
        origin: "finder".to_owned(),
        node: 1,
        lineage: Lineage::new(7),
        wins: 0,
        losses: 0,
        pinned: false,
    };

    let mut worker = store(2);
    let log = worker.events().len();
    let scopes = worker.scopes().count();
    let agents = worker.agent_count();

    let outcome = worker.import(bundle).expect("valid bundle");
    assert_eq!(
        outcome,
        ImportOutcome::Rejected(Rejection::EmptyJob),
        "a job with no name is turned away"
    );

    assert_eq!(worker.events().len(), log, "a rejection logs nothing");
    assert_eq!(worker.scopes().count(), scopes, "and creates no room");
    assert_eq!(worker.agent_count(), agents, "and registers no agent");
}
