//! Behaviour of the gate, exercised through the public API.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{Admission, Candidate, Cause, Error, Params, Path, Rejection, Status, Store};
use {criterion as _, proptest as _, serde_json as _};

fn store(seed_phase: usize) -> Store<&'static str> {
    Store::new(Params {
        seed_phase,
        ..Params::default()
    })
    .expect("default parameters are valid")
}

#[test]
fn seed_phase_waives_the_disproof_rule() {
    let mut store = store(2);
    let root = store.root_scope();
    let a = store.agent("a");

    let first = store
        .admit(Candidate::new("job", root, a, "one"))
        .expect("valid ids");
    assert!(matches!(first.path(), Some(Path::Vacancy)));

    // The slot is filled now, but the seed phase still admits without disproof.
    let second = store
        .admit(Candidate::new("job", root, a, "two"))
        .expect("valid ids");
    assert!(matches!(second.path(), Some(Path::Seed)));

    // Seed phase over: a third claim for the same job must disprove something.
    let third = store
        .admit(Candidate::new("job", root, a, "three"))
        .expect("valid ids");
    assert_eq!(third.rejection(), Some(&Rejection::NoDisproof));
    assert!(!first.id().unwrap().eq(&second.id().unwrap()));
}

#[test]
fn a_restatement_is_rejected_and_names_the_original() {
    let mut store = store(0);
    let root = store.root_scope();
    let a = store.agent("a");
    let original = store
        .admit(Candidate::new("job", root, a, "same"))
        .expect("valid ids")
        .id()
        .expect("admitted");

    let verdict = store
        .admit(Candidate::new("job", root, a, "same"))
        .expect("valid ids");
    assert_eq!(
        verdict.rejection(),
        Some(&Rejection::Restatement { existing: original })
    );
    assert_eq!(
        verdict.rejection().map(Rejection::code),
        Some("restatement")
    );
    assert_eq!(store.active_count(), 1, "a rejected candidate adds nothing");
}

#[test]
fn the_same_payload_in_another_scope_is_not_a_restatement() {
    let mut store = store(0);
    let root = store.root_scope();
    let a = store.agent("a");
    let kitchen = store.scope("kitchen", root).expect("root exists");
    let garage = store.scope("garage", root).expect("root exists");

    assert!(
        store
            .admit(Candidate::new("job", kitchen, a, "x"))
            .expect("valid ids")
            .is_admitted()
    );
    assert!(
        store
            .admit(Candidate::new("job", garage, a, "x"))
            .expect("valid ids")
            .is_admitted()
    );
}

#[test]
fn falsifying_supersedes_every_cited_tile() {
    // Two competitors for one job: the second is admitted through the seed rule
    // by configuring a seed phase, so both end up active.
    let mut seeded = Store::new(Params {
        seed_phase: 5,
        ..Params::default()
    })
    .expect("valid");
    let sroot = seeded.root_scope();
    let sa = seeded.agent("a");
    let one = seeded
        .admit(Candidate::new("job", sroot, sa, "one"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let two = seeded
        .admit(Candidate::new("job", sroot, sa, "two"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    assert_eq!(seeded.active_count(), 2);

    let three = seeded
        .admit(Candidate::new("job", sroot, sa, "three").falsifies([one, two, one]))
        .expect("valid ids")
        .id()
        .expect("admitted");
    assert_eq!(
        seeded.get(one).unwrap().status(),
        Status::Superseded { by: three }
    );
    assert_eq!(
        seeded.get(two).unwrap().status(),
        Status::Superseded { by: three }
    );
    let new = seeded.get(three).unwrap();
    assert_eq!(
        new.supersedes(),
        &[one, two],
        "duplicate citations are collapsed"
    );
    assert_eq!(seeded.active_count(), 1);
}

#[test]
fn citations_are_checked() {
    let mut store = store(0);
    let root = store.root_scope();
    let a = store.agent("a");
    let other = store.agent("other");
    let one = store
        .admit(Candidate::new("job", root, a, "one"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let elsewhere = store.scope("elsewhere", root).expect("root exists");
    let foreign = store
        .admit(Candidate::new("job", elsewhere, other, "elsewhere"))
        .expect("valid ids")
        .id()
        .expect("admitted");

    // Citing a tile that fills the same job in another scope is a foreign citation.
    let verdict = store
        .admit(Candidate::new("job", root, a, "two").falsifies([foreign]))
        .expect("valid ids");
    assert_eq!(
        verdict.rejection(),
        Some(&Rejection::ForeignCitation { cited: foreign })
    );

    // Citing a tile that does not exist is an unknown citation, not an error.
    let ghost = servo_mind::TileId::from_raw(999);
    let verdict = store
        .admit(Candidate::new("job", root, a, "two").falsifies([ghost]))
        .expect("valid ids");
    assert_eq!(
        verdict.rejection(),
        Some(&Rejection::UnknownCitation { cited: ghost })
    );

    // Once a tile is superseded it can no longer be cited.
    let two = store
        .admit(Candidate::new("job", root, a, "two").falsifies([one]))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let verdict = store
        .admit(Candidate::new("job", root, a, "three").falsifies([one]))
        .expect("valid ids");
    assert_eq!(
        verdict.rejection(),
        Some(&Rejection::StaleCitation { cited: one })
    );
    assert!(store.get(two).unwrap().is_active());
}

#[test]
fn an_empty_job_is_rejected() {
    let mut store = store(0);
    let root = store.root_scope();
    let a = store.agent("a");
    let verdict = store
        .admit(Candidate::new("", root, a, "x"))
        .expect("valid ids");
    assert_eq!(verdict.rejection(), Some(&Rejection::EmptyJob));
}

#[test]
fn unknown_identifiers_are_errors_not_rejections() {
    let mut store = store(0);
    let root = store.root_scope();
    let a = store.agent("a");
    let ghost_scope = servo_mind::ScopeId::from_raw(42);
    let ghost_agent = servo_mind::AgentId::from_raw(42);

    let error = store
        .admit(Candidate::new("job", ghost_scope, a, "x"))
        .unwrap_err();
    assert_eq!(error, Error::UnknownScope { id: ghost_scope });
    let error = store
        .admit(Candidate::new("job", root, ghost_agent, "x"))
        .unwrap_err();
    assert_eq!(error, Error::UnknownAgent { id: ghost_agent });
}

#[test]
fn a_retracted_tile_leaves_a_vacancy() {
    let mut store = store(0);
    let root = store.root_scope();
    let a = store.agent("a");
    let one = store
        .admit(Candidate::new("job", root, a, "one"))
        .expect("valid ids")
        .id()
        .expect("admitted");

    store.retract(one).expect("active");
    assert_eq!(store.get(one).unwrap().status(), Status::Retracted);

    let two = store
        .admit(Candidate::new("job", root, a, "two"))
        .expect("valid ids");
    assert!(matches!(two.path(), Some(Path::Vacancy)));
    assert_eq!(
        store.get(one).unwrap().superseded_by(),
        None,
        "retraction does not revive"
    );

    // Retracting twice is an error: the tile is no longer active.
    assert_eq!(store.retract(one), Err(Error::NotActive { id: one }));
}

#[test]
fn preview_changes_nothing() {
    let mut store = store(0);
    let root = store.root_scope();
    let a = store.agent("a");
    let one = store
        .admit(Candidate::new("job", root, a, "one"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    store.record_outcome(one, true).expect("active");
    let before = store.fingerprint();
    let now = store.now();
    let events = store.events().len();

    let verdict = store
        .preview(&Candidate::new("job", root, a, "two"))
        .expect("valid ids");
    assert_eq!(verdict.rejection(), Some(&Rejection::NoDisproof));
    assert_eq!(store.fingerprint(), before);
    assert_eq!(store.now(), now);
    assert_eq!(store.events().len(), events, "no event was logged");
}

#[test]
fn preview_predicts_the_identifier_the_tile_will_get() {
    let mut store = store(0);
    let root = store.root_scope();
    let a = store.agent("a");
    let previewed = store
        .preview(&Candidate::new("job", root, a, "one"))
        .expect("valid ids")
        .id()
        .expect("vacancy");
    let admitted = store
        .admit(Candidate::new("job", root, a, "one"))
        .expect("valid ids");
    assert_eq!(Admission::id(&admitted), Some(previewed));
}

#[test]
fn swept_knowledge_can_be_rediscovered_with_a_fresh_record() {
    let mut store = store(0);
    let root = store.root_scope();
    let a = store.agent("a");
    let first = store
        .admit(Candidate::new("job", root, a, "one"))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let rival = store
        .admit(Candidate::new("job", root, a, "rival").falsifies([first]))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let _ = rival;
    // `first` is superseded, not swept, so it cannot be rediscovered...
    let verdict = store
        .admit(Candidate::new("job", root, a, "one"))
        .expect("valid ids");
    assert!(verdict.is_rejected());

    // ...but once the sweep has removed a tile, its content may return.
    for _ in 0..6 {
        store.record_outcome(rival, false).expect("active");
    }
    store.sweep();
    assert_eq!(
        store.get(rival).unwrap().status(),
        Status::Dead {
            cause: Cause::Discredited
        }
    );
    let back = store
        .admit(Candidate::new("job", root, a, "rival"))
        .expect("valid ids");
    assert_eq!(
        back.path(),
        Some(&Path::Rediscovered { predecessor: rival })
    );
    let fresh = back.id().expect("admitted");
    assert_ne!(fresh, rival);
    assert_eq!(
        store.get(fresh).unwrap().wins(),
        0,
        "the record starts over"
    );
    assert!(
        matches!(store.get(rival).unwrap().status(), Status::Dead { .. }),
        "the tombstone stays"
    );
}
