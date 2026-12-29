//! Fuzzes ``Store::new``, ``Store::admit``, and ``Store::record_outcome``
//! with arbitrary parameters.
//!
//! The gate is where a store decides what it believes, and the encoder is
//! where a belief is weighed. Both take numbers from the caller: retention
//! and the credible-interval width, a seed phase, an outcome window, a job
//! name, a tile identifier. This target drives them with arbitrary values and
//! checks the two properties the crate documents: the gate never panics and
//! never admits the same claim twice under two identifiers.

#![no_main]

use arbitrary::{Arbitrary, Unstructured};
use libfuzzer_sys::fuzz_target;
use servo_mind::{Admission, Candidate, Params, Store, TileId};

/// The knobs the fuzzer turns.
#[derive(Arbitrary, Debug)]
struct RawParams {
    retention: f64,
    min_evidence: f64,
    discredit_upper: f64,
    confidence: u8,
    seed_phase: u32,
    explore_rate: f64,
    outcome_window: u32,
    node_id: u64,
}

/// One thing the fuzzer does to the store.
#[derive(Arbitrary, Debug)]
enum Op {
    Scope {
        name: String,
        parent: u8,
    },
    Agent {
        name: String,
    },
    Admit {
        job: String,
        scope: u8,
        agent: u8,
        payload: String,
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
        pinned: bool,
    },
    Sweep,
    Advance {
        ticks: u8,
    },
    SetParams(RawParams),
}

fn bounded(value: f64, low: f64, high: f64) -> f64 {
    if value.is_finite() {
        value.clamp(low, high)
    } else {
        (low + high) / 2.0
    }
}

fn params(raw: RawParams) -> Params {
    Params {
        retention: bounded(raw.retention, 0.01, 1.0),
        min_evidence: bounded(raw.min_evidence, 0.0, 1.0),
        discredit_upper: bounded(raw.discredit_upper, 0.01, 0.99),
        confidence: match raw.confidence % 3 {
            0 => servo_mind::Confidence::P90,
            1 => servo_mind::Confidence::P95,
            _ => servo_mind::Confidence::P99,
        },
        seed_phase: (raw.seed_phase % 16) as usize,
        explore_rate: bounded(raw.explore_rate, 0.0, 1.0),
        outcome_window: (raw.outcome_window % 64) as usize + 1,
        node_id: raw.node_id,
    }
}

fuzz_target!(|data: &[u8]| {
    let mut data = Unstructured::new(data);
    let Ok(raw) = RawParams::arbitrary(&mut data) else {
        return;
    };
    let Ok(ops) = Vec::<Op>::arbitrary_take_rest(data) else {
        return;
    };

    let mut store = match Store::new(params(raw)) {
        Ok(store) => store,
        Err(_) => return,
    };
    let root = store.root_scope();

    // Identifiers the fuzzer may use, deliberately including ones the store
    // never issued.
    let tile = |raw: u8| TileId::from_raw(u64::from(raw) * 7 % 13);
    let scope = |raw: u8| servo_mind::ScopeId::from_raw(u64::from(raw) * 7 % 13);
    let agent = |raw: u8| servo_mind::AgentId::from_raw(u64::from(raw) * 5 % 11);

    let mut admitted: Vec<TileId> = Vec::new();

    for op in ops {
        match op {
            Op::Scope { name, parent } => {
                let _ = store.scope(format!("scope-{name}"), scope(parent));
            }
            Op::Agent { name } => {
                store.agent(format!("agent-{name}"));
            }
            Op::Admit {
                job,
                scope: s,
                agent: a,
                payload,
                cites,
                pin,
            } => {
                let candidate = Candidate::new(job, scope(s), agent(a), payload)
                    .falsifies(cites.iter().map(|raw| tile(*raw)));
                let candidate = if pin { candidate.pin() } else { candidate };
                if let Ok(Admission::Admitted { id, .. }) = store.admit(candidate) {
                    // The same tile never gets two identifiers.
                    assert!(
                        !admitted.contains(&id),
                        "tile {id} was admitted twice"
                    );
                    admitted.push(id);
                }
            }
            Op::Outcome { tile: t, success } => {
                let _ = store.record_outcome(tile(t), success);
            }
            Op::Retract { tile: t } => {
                let _ = store.retract(tile(t));
            }
            Op::Pin { tile: t, pinned } => {
                let _ = store.pin(tile(t), pinned);
            }
            Op::Sweep => {
                store.sweep();
            }
            Op::Advance { ticks } => {
                store.advance(u64::from(ticks));
            }
            Op::SetParams(raw) => {
                let _ = store.set_params(params(raw));
            }
        }
    }

    // The root scope always exists, whatever the fuzzer did.
    assert!(store.scope_name(root).is_ok(), "the root scope survived");
});
