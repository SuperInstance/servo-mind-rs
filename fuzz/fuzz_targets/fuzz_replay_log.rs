//! Fuzzes ``Store::replay`` with arbitrary event sequences.
//!
//! Replay is the one place where the store trusts a log it did not build, so
//! it must reject anything malformed without panicking. The events here are
//! arbitrary: identifiers point at tiles that were never admitted, scopes and
//! agents that do not exist, and parameters that are out of range.
//!
//! The log always opens with a valid parameters event, so replay gets past
//! its first check and actually walks the rest of the log; without that, an
//! invalid first event would end every run at event zero.

#![no_main]

use arbitrary::{Arbitrary, Result, Unstructured};
use libfuzzer_sys::fuzz_target;
use servo_mind::{
    AgentId, Cause, Checkpoint, Confidence, Event, Lineage, Outcome, Params, ScopeId, ScopeRecord,
    Store, TileId, TileKind,
};

/// One arbitrary event, before it becomes a real [`Event`].
#[derive(Arbitrary, Debug)]
enum RawEvent {
    Params {
        retention: f64,
        min_evidence: f64,
        discredit_upper: f64,
        confidence: u8,
        seed_phase: u32,
        explore_rate: f64,
        outcome_window: u32,
        node_id: u64,
    },
    Scope {
        name: String,
        parent: Option<u64>,
    },
    Agent {
        name: String,
    },
    Admit {
        job: String,
        scope: u64,
        origin: u64,
        payload: String,
        kind: u8,
        supersedes: Vec<u64>,
        pinned: bool,
    },
    Outcome {
        tile: u64,
        success: bool,
    },
    Adopt {
        tile: u64,
        wins: u64,
        losses: u64,
    },
    Retract {
        tile: u64,
    },
    Pin {
        tile: u64,
        pinned: bool,
    },
    Sweep {
        dead: Vec<(u64, u8)>,
    },
    Checkpoint {
        now: u64,
        admissions: u32,
        outcomes: Vec<(u64, bool, u64)>,
    },
    Fold {
        scope: u64,
        tile: u64,
    },
    Unfold {
        scope: u64,
    },
    Tick,
}

/// Keeps a float finite and inside a range, so the fuzzer spends its time on
/// the log's shape rather than on `NaN`.
fn bounded(value: f64, low: f64, high: f64) -> f64 {
    if value.is_finite() {
        value.clamp(low, high)
    } else {
        (low + high) / 2.0
    }
}

fn confidence(raw: u8) -> Confidence {
    match raw % 3 {
        0 => Confidence::P90,
        1 => Confidence::P95,
        _ => Confidence::P99,
    }
}

fn raw_event(data: &mut Unstructured<'_>) -> Result<Event<String>> {
    Ok(match RawEvent::arbitrary(data)? {
        RawEvent::Params {
            retention,
            min_evidence,
            discredit_upper,
            confidence: level,
            seed_phase,
            explore_rate,
            outcome_window,
            node_id,
        } => Event::Params {
            params: Params {
                retention: bounded(retention, 0.01, 1.0),
                min_evidence: bounded(min_evidence, 0.0, 1.0),
                discredit_upper: bounded(discredit_upper, 0.01, 0.99),
                confidence: confidence(level),
                seed_phase: (seed_phase % 16) as usize,
                explore_rate: bounded(explore_rate, 0.0, 1.0),
                outcome_window: (outcome_window % 64) as usize + 1,
                node_id,
            },
        },
        RawEvent::Scope { name, parent } => Event::Scope {
            name,
            parent: parent.map(ScopeId::from_raw),
        },
        RawEvent::Agent { name } => Event::Agent { name, home: None },
        RawEvent::Admit {
            job,
            scope,
            origin,
            payload,
            kind,
            supersedes,
            pinned,
        } => Event::Admit {
            job,
            scope: ScopeId::from_raw(scope),
            origin: AgentId::from_raw(origin),
            payload,
            lineage: Some(Lineage::new(scope ^ origin)),
            kind: if kind % 2 == 0 {
                TileKind::Claim
            } else {
                TileKind::FoldedScope {
                    scope: ScopeId::from_raw(scope),
                }
            },
            supersedes: supersedes.into_iter().map(TileId::from_raw).collect(),
            pinned,
        },
        RawEvent::Outcome { tile, success } => Event::Outcome {
            tile: TileId::from_raw(tile),
            success,
        },
        RawEvent::Adopt { tile, wins, losses } => Event::Adopt {
            tile: TileId::from_raw(tile),
            wins,
            losses,
        },
        RawEvent::Retract { tile } => Event::Retract {
            tile: TileId::from_raw(tile),
        },
        RawEvent::Pin { tile, pinned } => Event::Pin {
            tile: TileId::from_raw(tile),
            pinned,
        },
        RawEvent::Sweep { dead } => Event::Sweep {
            dead: dead
                .into_iter()
                .map(|(tile, cause)| {
                    (
                        TileId::from_raw(tile),
                        if cause % 2 == 0 {
                            Cause::Stale
                        } else {
                            Cause::Discredited
                        },
                    )
                })
                .collect(),
        },
        RawEvent::Checkpoint {
            now,
            admissions,
            outcomes,
        } => Event::Checkpoint(Checkpoint {
            now: servo_mind::Tick::from_raw(now),
            admissions: admissions as usize,
            tiles: Vec::new(),
            scopes: Vec::<ScopeRecord>::new(),
            agents: Vec::new(),
            outcomes: outcomes
                .into_iter()
                .map(|(tile, success, at)| Outcome {
                    tile: TileId::from_raw(tile),
                    success,
                    at: servo_mind::Tick::from_raw(at),
                })
                .collect(),
        }),
        RawEvent::Fold { scope, tile } => Event::Fold {
            scope: ScopeId::from_raw(scope),
            tile: TileId::from_raw(tile),
        },
        RawEvent::Unfold { scope } => Event::Unfold {
            scope: ScopeId::from_raw(scope),
        },
        RawEvent::Tick => Event::Tick,
    })
}

fuzz_target!(|data: &[u8]| {
    let mut data = Unstructured::new(data);
    let count = (data.int_in_range(0..=16).unwrap_or(0)) as usize;

    // A valid first event, so replay walks the whole log.
    let mut log = vec![Event::<String>::Params {
        params: Params::default(),
    }];

    for _ in 0..count {
        match raw_event(&mut data) {
            Ok(event) => log.push(event),
            Err(_) => break,
        }
    }

    // Replay must answer with an error, never with a panic.
    let _ = Store::replay(&log);

    // The same log, through JSON, must come back the same way.
    if let Ok(text) = serde_json::to_string(&log) {
        if let Ok(back) = serde_json::from_str::<Vec<Event<String>>>(&text) {
            assert_eq!(back, log, "the serde round trip changed the log");
        }
    }
});
