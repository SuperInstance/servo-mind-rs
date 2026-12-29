//! Property tests for the guarantees the crate documents.
//!
//! Each test generates stores and inputs at random and checks an invariant
//! that must hold for *every* input, not just the examples in the other test
//! files. Run with `cargo test --test properties`; failures print the seed
//! that reproduced them.

// These checks compare floats exactly on purpose: the crate's arithmetic is
// deterministic, and several properties are about exact ties and exact bounds.
#![allow(clippy::float_cmp)]

use proptest::prelude::*;
#[cfg(feature = "serde")]
use serde as _;
use {criterion as _, serde_json as _};

use servo_mind::{
    Admission, Candidate, Cause, Confidence, Error, Event, Params, Servo, Stamp, Status, Store,
    TileId,
};
use servo_mind::{AgentId, ScopeId};

/// A payload that is cheap to generate, compare, and hash.
type Payload = u16;

fn params_strategy() -> impl Strategy<Value = Params> {
    (
        (0.90_f64..=1.0_f64).prop_map(|value| (value * 1_000.0).round() / 1_000.0),
        0.0_f64..2.0,
        (0.05_f64..0.95).prop_map(|value| (value * 100.0).round() / 100.0),
        prop_oneof![
            Just(Confidence::P90),
            Just(Confidence::P95),
            Just(Confidence::P99)
        ],
        0_usize..5,
        0.0_f64..1.0,
        1_usize..64,
    )
        .prop_map(
            |(
                retention,
                min_evidence,
                discredit_upper,
                confidence,
                seed_phase,
                explore_rate,
                outcome_window,
            )| Params {
                retention,
                min_evidence,
                discredit_upper,
                confidence,
                seed_phase,
                explore_rate,
                outcome_window,
                node_id: 0,
            },
        )
}

/// One thing a user might do to a store.
#[derive(Debug, Clone)]
enum Op {
    Scope {
        name: u8,
        parent: u8,
    },
    Agent {
        name: u8,
    },
    Admit {
        job: u8,
        scope: u8,
        agent: u8,
        payload: Payload,
        cites: Vec<u8>,
        pin: bool,
    },
    Outcome {
        tile: u8,
        success: bool,
    },
    Retract {
        tile: u8,
    },
    Pin {
        tile: u8,
        pin: bool,
    },
    Sweep,
    Advance(u8),
    Fold {
        scope: u8,
        payload: Payload,
    },
    Unfold {
        tile: u8,
    },
    SetParams(Params),
    ServoCycle,
    Compact,
    ExportImport {
        tile: u8,
    },
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (any::<u8>(), any::<u8>()).prop_map(|(name, parent)| Op::Scope { name, parent }),
        any::<u8>().prop_map(|name| Op::Agent { name }),
        (
            any::<u8>(),
            any::<u8>(),
            any::<u8>(),
            any::<Payload>(),
            prop::collection::vec(any::<u8>(), 0..3),
            any::<bool>(),
        )
            .prop_map(|(job, scope, agent, payload, cites, pin)| Op::Admit {
                job,
                scope,
                agent,
                payload,
                cites,
                pin
            }),
        (any::<u8>(), any::<bool>()).prop_map(|(tile, success)| Op::Outcome { tile, success }),
        any::<u8>().prop_map(|tile| Op::Retract { tile }),
        (any::<u8>(), any::<bool>()).prop_map(|(tile, pin)| Op::Pin { tile, pin }),
        Just(Op::Sweep),
        any::<u8>().prop_map(Op::Advance),
        (any::<u8>(), any::<Payload>()).prop_map(|(scope, payload)| Op::Fold { scope, payload }),
        any::<u8>().prop_map(|tile| Op::Unfold { tile }),
        params_strategy().prop_map(Op::SetParams),
        Just(Op::ServoCycle),
        Just(Op::Compact),
        any::<u8>().prop_map(|tile| Op::ExportImport { tile }),
    ]
}

/// Runs the operations, deliberately passing identifiers that may not exist.
/// Nothing here may panic; failures must come back as `Err`.
fn drive(store: &mut Store<Payload>, servo: &mut Servo, ops: &[Op]) {
    for op in ops {
        let id = |raw: u8| TileId::from_raw(u64::from(raw) * 7 % 13);
        let scope = |raw: u8| ScopeId::from_raw(u64::from(raw) * 7 % 13);
        let agent = |raw: u8| AgentId::from_raw(u64::from(raw) * 5 % 11);
        match op {
            Op::Scope { name, parent } => {
                let _ = store.scope(format!("scope-{name}"), scope(*parent));
            }
            Op::Agent { name } => {
                let _ = store.agent(format!("agent-{name}"));
            }
            Op::Admit {
                job,
                scope: s,
                agent: a,
                payload,
                cites,
                pin,
            } => {
                let mut candidate =
                    Candidate::new(format!("job-{job}"), scope(*s), agent(*a), *payload)
                        .falsifies(cites.iter().map(|raw| id(*raw)));
                if *pin {
                    candidate = candidate.pin();
                }
                let _ = store.admit(candidate);
            }
            Op::Outcome { tile, success } => {
                let _ = store.record_outcome(id(*tile), *success);
            }
            Op::Retract { tile } => {
                let _ = store.retract(id(*tile));
            }
            Op::Pin { tile, pin } => {
                let _ = store.pin(id(*tile), *pin);
            }
            Op::Sweep => {
                let _ = store.sweep();
            }
            Op::Advance(ticks) => store.advance(u64::from(*ticks)),
            Op::Fold { scope: s, payload } => {
                let _ = store.fold(scope(*s), *payload);
            }
            Op::Unfold { tile } => {
                let _ = store.unfold(id(*tile));
            }
            Op::SetParams(params) => {
                let _ = store.set_params(params.clone());
            }
            Op::ServoCycle => {
                let _ = servo.cycle(store);
            }
            Op::Compact => {
                store.compact();
            }
            Op::ExportImport { tile } => {
                // A store that re-imports its own bundle: a restatement at
                // best, never a second copy of the tile.
                if let Ok(bundle) = store.export(id(*tile)) {
                    let _ = store.import(bundle);
                }
            }
        }
    }
}

/// Turns an error into a proptest failure so the failing case is shrunk and
/// reported rather than aborting the whole test with a panic.
fn fail(error: impl core::fmt::Display) -> TestCaseError {
    TestCaseError::fail(error.to_string())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn random_operations_never_panic_and_replay_exactly(ops in prop::collection::vec(op_strategy(), 1..60)) {
        let mut store = Store::<Payload>::new(Params::default()).map_err(fail)?;
        let mut servo = Servo::default();
        drive(&mut store, &mut servo, &ops);

        // Replay reproduces the store bit for bit.
        let rebuilt = Store::replay(store.events()).map_err(|e| fail(format!("own log must replay: {e}")))?;
        prop_assert_eq!(rebuilt.fingerprint(), store.fingerprint());
        prop_assert_eq!(rebuilt.now(), store.now());

        // Invariants that must hold after any sequence.
        for tile in store.iter() {
            match tile.status() {
                Status::Superseded { by } => {
                    let successor = store.get(by).ok_or_else(|| fail(format!("{} superseded by a ghost {by}", tile.id())))?;
                    prop_assert!(successor.supersedes().contains(&tile.id()));
                }
                Status::Dead { cause } => {
                    prop_assert!(matches!(cause, Cause::Stale | Cause::Discredited));
                }
                _ => {}
            }
        }
        // Every event is a tick. Compaction is the one exception: it replaces
        // the log with a parameters event and a checkpoint, neither of which
        // moves the clock, so afterwards the log can be one event longer than
        // the clock's count and never longer.
        let compacted = store
            .events()
            .iter()
            .any(|event| matches!(event, Event::Checkpoint(_)));
        let events = store.events().len() as u64;
        if compacted {
            prop_assert!(events <= store.now().get() + 1);
        } else {
            prop_assert_eq!(events, store.now().get());
        }
    }

    #[test]
    fn the_gate_is_a_pure_function(ops in prop::collection::vec(op_strategy(), 1..40), job in 0u8..4, payload in any::<Payload>(), cites in prop::collection::vec(0u8..13, 0..2)) {
        let mut store = Store::<Payload>::new(Params::default()).map_err(fail)?;
        let mut servo = Servo::default();
        drive(&mut store, &mut servo, &ops);
        let root = store.root_scope();
        let agent = store.agent("probe");
        let candidate = Candidate::new(format!("job-{job}"), root, agent, payload).falsifies(cites.iter().map(|raw| TileId::from_raw(u64::from(*raw) * 7 % 13)));

        let before = store.fingerprint();
        let first = store.preview(&candidate).map_err(fail)?;
        let second = store.preview(&candidate).map_err(fail)?;
        prop_assert_eq!(&first, &second);
        prop_assert_eq!(store.fingerprint(), before, "preview must not mutate");

        // An admitted preview becomes real with the promised identifier.
        if let Some(promised) = first.id() {
            let actual = store.admit(candidate).map_err(fail)?;
            prop_assert_eq!(Admission::id(&actual), Some(promised));
            prop_assert!(store.get(promised).is_some());
        } else {
            prop_assert!(first.is_rejected());
            let events = store.events().len();
            let actual = store.admit(candidate).map_err(fail)?;
            prop_assert!(actual.is_rejected());
            prop_assert_eq!(store.events().len(), events, "rejections are not events");
        }
    }

    #[test]
    fn candidates_are_sorted_strongest_first_with_stable_ties(ops in prop::collection::vec(op_strategy(), 1..40)) {
        let mut store = Store::<Payload>::new(Params::default()).map_err(fail)?;
        let mut servo = Servo::default();
        drive(&mut store, &mut servo, &ops);
        let retention = store.params().retention;
        let now = store.now();
        for scope_id in 0u64..13 {
            for job in 0u8..4 {
                let ranked = store.candidates(&format!("job-{job}"), ScopeId::from_raw(scope_id));
                for pair in ranked.windows(2) {
                    let (a, b) = (&pair[0], &pair[1]);
                    let (sa, sb) = (a.strength(retention, now), b.strength(retention, now));
                    prop_assert!(sa > sb || (sa == sb && a.id() < b.id()), "{a:?} before {b:?}");
                    prop_assert!(a.is_active());
                }
            }
        }
    }

    #[test]
    fn servo_steps_are_bounded(win in any::<bool>()) {
        let _ = win;
        let mut store = Store::<Payload>::new(Params::default()).map_err(fail)?;
        let root = store.root_scope();
        let agent = store.agent("a");
        // Pinned, so that a long run of failures cannot sweep it out from under the test.
        let tile = store.admit(Candidate::new("j", root, agent, 1).pin()).map_err(fail)?.id().ok_or_else(|| TestCaseError::fail("expected an admission"))?;
        let mut servo = Servo::default();
        let mut previous = store.params().clone();
        for _ in 0..200 {
            store.record_outcome(tile, win).map_err(fail)?;
            let report = servo.cycle(&mut store).map_err(fail)?;
            for adjustment in &report.adjustments {
                prop_assert!((adjustment.to - adjustment.from).abs() <= 0.05 + 1e-12, "{adjustment:?}");
                prop_assert!(adjustment.to != adjustment.from);
            }
            prop_assert!((0.9..=0.999).contains(&store.params().retention));
            prop_assert!((0.0..=0.5).contains(&store.params().explore_rate));
            prop_assert_eq!(store.params().min_evidence, previous.min_evidence, "the servo touches only its two parameters");
            prop_assert_eq!(store.params().seed_phase, previous.seed_phase);
            previous = store.params().clone();
        }
    }

    #[test]
    fn intervals_contain_the_mean_and_shrink_with_evidence(wins in 0u32..200, losses in 0u32..200, scale in prop_oneof![Just(1.0_f64), Just(10.0), Just(100.0)]) {
        use servo_mind::Beta;
        let small = Beta::new(f64::from(wins), f64::from(losses));
        let large = Beta::new(f64::from(wins) * scale, f64::from(losses) * scale);
        for confidence in [Confidence::P90, Confidence::P95, Confidence::P99] {
            let interval = small.interval(confidence);
            prop_assert!((0.0..=1.0).contains(&interval.lower));
            prop_assert!((0.0..=1.0).contains(&interval.upper));
            prop_assert!(interval.lower <= interval.upper);
            prop_assert!(interval.lower <= small.mean() + 1e-12 && small.mean() <= interval.upper + 1e-12, "{small:?} {interval:?}");
            if wins + losses > 0 {
                prop_assert!(large.interval(confidence).width() <= small.interval(confidence).width() + 1e-12);
            }
        }
    }

    #[test]
    fn evaporation_is_monotone_and_zero_when_retention_is_one(retention in 0.90_f64..=1.0, wins in 0u32..50, losses in 0u32..50) {
        let mut store = Store::<u8>::new(Params { retention: (retention * 1_000.0).round() / 1_000.0, ..Params::default() }).map_err(fail)?;
        let root = store.root_scope();
        let agent = store.agent("a");
        let tile = store.admit(Candidate::new("j", root, agent, 0)).map_err(fail)?.id().ok_or_else(|| TestCaseError::fail("expected an admission"))?;
        for _ in 0..wins {
            store.record_outcome(tile, true).map_err(fail)?;
        }
        for _ in 0..losses {
            store.record_outcome(tile, false).map_err(fail)?;
        }
        let retention = store.params().retention;
        let start = store.now();
        let mut previous = tile_freshness(&store, tile, retention);
        for step in 1..400_u64 {
            let now = servo_mind::Tick::from_raw(start.get() + step);
            let freshness = tile_freshness_at(&store, tile, retention, now);
            prop_assert!(freshness <= previous + 1e-9, "freshness rose over time");
            previous = freshness;
        }
        if retention == 1.0 {
            prop_assert!((previous - tile_freshness(&store, tile, retention)).abs() < 1e-9);
        }
    }

    #[test]
    fn lamport_stamps_obey_happens_before(local in any::<u64>(), remote_tick in any::<u64>(), a in any::<u64>(), b in any::<u64>()) {
        use servo_mind::Tick;
        let origin = AgentId::from_raw(a);
        let mut here = Stamp::new(Tick::from_raw(local % 1_000), origin);
        let there = Stamp::new(Tick::from_raw(remote_tick % 1_000), AgentId::from_raw(b));

        // Ticking is strictly monotone.
        let ticked = here.next();
        prop_assert!(here < ticked);

        // Observing a remote stamp always moves past it, and never goes backwards.
        let before = here;
        here.observe(&there);
        prop_assert!(here > there);
        prop_assert!(here >= before);

        // Total order is consistent: both sides agree on which stamp is later.
        let mirrored = there.cmp(&before);
        prop_assert_eq!(before.cmp(&there), mirrored.reverse());
    }

    #[test]
    fn unknown_identifiers_are_errors_never_panics(raw in any::<u64>(), params in params_strategy()) {
        let mut store = Store::<Payload>::new(params).map_err(fail)?;
        let ghost = TileId::from_raw(raw);
        let ghost_scope = ScopeId::from_raw(raw);
        let ghost_agent = AgentId::from_raw(raw);
        prop_assert_eq!(store.record_outcome(ghost, true), Err(Error::UnknownTile { id: ghost }));
        prop_assert_eq!(store.retract(ghost), Err(Error::UnknownTile { id: ghost }));
        prop_assert_eq!(store.pin(ghost, true), Err(Error::UnknownTile { id: ghost }));
        prop_assert_eq!(store.unfold(ghost), Err(Error::UnknownTile { id: ghost }));
        prop_assert_eq!(store.fold(ghost_scope, 0), Err(Error::UnknownScope { id: ghost_scope }));
        let scope_name = store.scope_name(ghost_scope);
        let scope_is_unknown = matches!(scope_name, Err(Error::UnknownScope { id }) if id == ghost_scope);
        prop_assert!(scope_is_unknown);
        let agent_name = store.agent_name(ghost_agent);
        let agent_is_unknown = matches!(agent_name, Err(Error::UnknownAgent { id }) if id == ghost_agent);
        prop_assert!(agent_is_unknown);
        let candidate = Candidate::new("j", ghost_scope, ghost_agent, 0);
        let admitted = store.admit(candidate);
        let admit_is_unknown = matches!(admitted, Err(Error::UnknownScope { id }) if id == ghost_scope);
        prop_assert!(admit_is_unknown);
    }
}

fn tile_freshness(store: &Store<u8>, tile: TileId, retention: f64) -> f64 {
    tile_freshness_at(store, tile, retention, store.now())
}

fn tile_freshness_at(
    store: &Store<u8>,
    tile: TileId,
    retention: f64,
    now: servo_mind::Tick,
) -> f64 {
    store
        .get(tile)
        .map_or(f64::INFINITY, |tile| tile.freshness(retention, now))
}
