//! Room ↔ tile folding and lookup by job.

#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{Candidate, Error, Params, Store, TileKind};
use {criterion as _, proptest as _, serde_json as _};

#[test]
fn fold_creates_a_pinned_tile_in_the_parent_named_after_the_room() {
    let mut store = Store::<&'static str>::new(Params::default()).expect("valid");
    let root = store.root_scope();
    let kitchen = store.scope("kitchen", root).expect("root exists");
    let author = store.agent("a");
    let cooker = store
        .admit(Candidate::new("cook", kitchen, author, "cooker"))
        .expect("valid ids")
        .id()
        .expect("admitted");

    let handle = store
        .fold(kitchen, "a chamber that cooks")
        .expect("kitchen has a parent");
    let tile = store.get(handle).expect("the fold created a tile");
    assert_eq!(
        tile.job(),
        "kitchen",
        "the tile is named by the chamber's purpose"
    );
    assert_eq!(tile.scope(), root);
    assert_eq!(tile.kind(), TileKind::FoldedScope { scope: kitchen });
    assert!(tile.pinned(), "a handle is not a claim and is never swept");
    assert_eq!(store.is_folded(kitchen), Some(handle));
    assert!(
        store.get(cooker).expect("still there").is_active(),
        "folding moves nothing"
    );

    // Folding again returns the same tile.
    assert_eq!(store.fold(kitchen, "again").expect("valid"), handle);
}

#[test]
fn unfold_returns_the_room_and_round_trips() {
    let mut store = Store::<u8>::new(Params::default()).expect("valid");
    let root = store.root_scope();
    let chamber = store.scope("chamber", root).expect("root exists");
    let handle = store.fold(chamber, 0).expect("valid");

    assert_eq!(store.unfold(handle).expect("a folded scope"), chamber);
    assert_eq!(store.is_folded(chamber), None);
    // Unfolding an open room is a no-op, and the log stays replayable.
    let events = store.events().len();
    assert_eq!(store.unfold(handle).expect("valid"), chamber);
    assert_eq!(store.events().len(), events);
    assert!(Store::replay(store.events()).is_ok());
    assert!(store.get(handle).expect("the tile remains").is_active());

    let again = store.fold(chamber, 0).expect("valid");
    assert_ne!(again, handle, "a second fold makes a second tile");
    assert_eq!(store.unfold(again).expect("valid"), chamber);
}

#[test]
fn the_root_cannot_be_folded_and_claims_cannot_be_unfolded() {
    let mut store = Store::<u8>::new(Params::default()).expect("valid");
    let root = store.root_scope();
    assert_eq!(store.fold(root, 0), Err(Error::CannotFoldRoot));

    let author = store.agent("a");
    let claim = store
        .admit(Candidate::new("j", root, author, 0))
        .expect("valid ids")
        .id()
        .expect("admitted");
    assert_eq!(
        store.unfold(claim),
        Err(Error::NotAFoldedScope { id: claim })
    );
    assert_eq!(
        store.unfold(servo_mind::TileId::from_raw(99)),
        Err(Error::UnknownTile {
            id: servo_mind::TileId::from_raw(99)
        })
    );
    assert_eq!(
        store.fold(servo_mind::ScopeId::from_raw(99), 0),
        Err(Error::UnknownScope {
            id: servo_mind::ScopeId::from_raw(99)
        })
    );
}

#[test]
fn a_folded_tile_counts_as_a_candidate_for_its_name() {
    let mut store = Store::<u8>::new(Params::default()).expect("valid");
    let root = store.root_scope();
    let chamber = store.scope("fire-safety", root).expect("root exists");
    let handle = store.fold(chamber, 0).expect("valid");
    assert_eq!(
        store.best("fire-safety", root).map(servo_mind::Tile::id),
        Some(handle)
    );
}

#[test]
fn best_returns_the_strongest_active_tile_for_a_job() {
    let mut store = Store::<u8>::new(Params {
        seed_phase: 10,
        ..Params::default()
    })
    .expect("valid");
    let root = store.root_scope();
    let author = store.agent("a");
    let weak = store
        .admit(Candidate::new("j", root, author, 0))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let strong = store
        .admit(Candidate::new("j", root, author, 1))
        .expect("valid ids")
        .id()
        .expect("admitted");
    let untried = store
        .admit(Candidate::new("j", root, author, 2))
        .expect("valid ids")
        .id()
        .expect("admitted");
    for _ in 0..30 {
        store.record_outcome(strong, true).expect("active");
    }
    store.record_outcome(weak, false).expect("active");

    let ranked: Vec<_> = store
        .candidates("j", root)
        .iter()
        .copied()
        .map(servo_mind::Tile::id)
        .collect();
    assert_eq!(
        ranked,
        [strong, untried, weak],
        "90%+ first, then the untried (neutral 0.5), then the failing one"
    );
    assert_eq!(
        store.best("j", root).map(servo_mind::Tile::id),
        Some(strong)
    );
    assert_eq!(store.best("nothing", root), None);
}
