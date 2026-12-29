//! Bounded time: ``advance`` refuses to run forever, and ``try_advance`` says so.
//!
//! The store's clock is logical, and every tick is an event in the log, so an
//! unbounded tick count would grow the log without limit and never return.
//! These tests pin the bound: the bounded call reports, the unchecked call
//! panics instead of hanging.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::store::MAX_ADVANCE_TICKS;
use servo_mind::{Params, Store};
use {criterion as _, proptest as _, serde_json as _};

fn store() -> Store<u8> {
    Store::new(Params::default()).expect("valid parameters")
}

#[test]
fn try_advance_applies_a_small_count() {
    let mut store = store();
    assert!(store.try_advance(5).is_ok());
    assert_eq!(
        store.now().get(),
        6,
        "five ticks after the parameters event"
    );
    assert_eq!(store.events().len(), 6, "one tick event per tick");
}

#[test]
fn try_advance_of_zero_is_a_no_op() {
    let mut store = store();
    assert!(store.try_advance(0).is_ok());
    assert_eq!(store.events().len(), 1, "only the parameters event");
}

#[test]
fn try_advance_refuses_an_absurd_count() {
    let mut store = store();
    let error = store.try_advance(u64::MAX).expect_err("refused");
    assert!(!error.is_empty(), "the reason names the problem");
    assert_eq!(
        store.events().len(),
        1,
        "a refused advance leaves the store alone"
    );
}

#[test]
fn try_advance_refuses_just_past_the_bound() {
    let mut store = store();
    assert!(
        store.try_advance(MAX_ADVANCE_TICKS + 1).is_err(),
        "one tick past the bound is refused"
    );
    assert_eq!(store.events().len(), 1, "the store is untouched");
}

#[test]
fn try_advance_accepts_exactly_the_bound() {
    let mut store = store();
    assert!(
        store.try_advance(MAX_ADVANCE_TICKS).is_ok(),
        "the bound itself is allowed"
    );
}

#[test]
#[should_panic(expected = "above the maximum")]
fn advance_panics_above_the_bound() {
    let mut store = store();
    store.advance(MAX_ADVANCE_TICKS + 1);
}

#[test]
#[should_panic(expected = "above the maximum")]
fn advance_panics_on_an_absurd_count() {
    let mut store = store();
    store.advance(u64::MAX);
}

#[test]
fn advance_below_the_bound_still_works() {
    let mut store = store();
    store.advance(3);
    assert_eq!(store.now().get(), 4);
}
