//! The crate must be usable from a crate without `std`.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(feature = "serde")]
use serde as _;
use {criterion as _, proptest as _, serde_json as _};
extern crate alloc;

use servo_mind::{Candidate, Hunger, Params, Prober, Servo, Store};

#[test]
fn the_whole_api_works_without_std() {
    let mut store = Store::<u8>::new(Params::default()).expect("a std test harness can unwrap");
    let root = store.root_scope();
    let a = store.agent("no-std");
    let tile = store
        .admit(Candidate::new("job", root, a, 7))
        .expect("valid ids")
        .id()
        .expect("admitted");
    store.record_outcome(tile, true).expect("active");
    store.advance(3);
    let probe = Prober::default().next(&store, &Hunger::default());
    assert!(probe.is_some());
    let report = Servo::default().cycle(&mut store).expect("valid");
    assert_eq!(report.snapshot.epoch, 1);
    assert_eq!(store.sweep().len(), 0);
    assert_eq!(store.get(tile).map(servo_mind::Tile::payload), Some(&7));
    assert_eq!(
        store.best("job", root).map(servo_mind::Tile::id),
        Some(tile)
    );

    let log: alloc::vec::Vec<_> = store.events().to_vec();
    assert!(Store::<u8>::replay(&log).is_ok());
}
