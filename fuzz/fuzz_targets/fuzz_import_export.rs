//! Fuzzes the round trip ``Store::export`` → ``Store::import``.
//!
//! A tile that leaves a store comes back as a [`TileBundle`], and the
//! receiving store puts it through the same gate every candidate goes
//! through. The properties checked here are the ones the exchange module
//! promises: an export names a real job and scope, an import never panics,
//! and a tile that was admitted keeps its identity when it is exported again.

#![no_main]

use arbitrary::{Arbitrary, Unstructured};
use libfuzzer_sys::fuzz_target;
use servo_mind::{Candidate, ImportOutcome, Params, Store, TileId};

/// One thing the fuzzer does to the sending store.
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
    Sweep,
    Advance {
        ticks: u8,
    },
}

fuzz_target!(|data: &[u8]| {
    let data = Unstructured::new(data);
    let Ok(ops) = Vec::<Op>::arbitrary_take_rest(data) else {
        return;
    };

    // The sending store: tiles the fuzzer admits, with a scope tree and an
    // agent to attribute them to.
    let mut sender = match Store::new(Params {
        node_id: 7,
        ..Params::default()
    }) {
        Ok(store) => store,
        Err(_) => return,
    };
    let root = sender.root_scope();
    let scope = |raw: u8| servo_mind::ScopeId::from_raw(u64::from(raw) * 7 % 13);
    let agent = |raw: u8| servo_mind::AgentId::from_raw(u64::from(raw) * 5 % 11);
    let tile = |raw: u8| TileId::from_raw(u64::from(raw) * 7 % 13);

    let mut admitted: Vec<TileId> = Vec::new();

    for op in ops {
        match op {
            Op::Scope { name, parent } => {
                let _ = sender.scope(format!("scope-{name}"), scope(parent));
            }
            Op::Agent { name } => {
                sender.agent(format!("agent-{name}"));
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
                if let Ok(servo_mind::Admission::Admitted { id, .. }) = sender.admit(candidate) {
                    admitted.push(id);
                }
            }
            Op::Outcome { tile: t, success } => {
                let _ = sender.record_outcome(tile(t), success);
            }
            Op::Sweep => {
                sender.sweep();
            }
            Op::Advance { ticks } => {
                sender.advance(u64::from(ticks));
            }
        }
    }

    // The receiving store: a different node, so the imported tile is a copy
    // and not a rediscovery.
    let mut receiver = match Store::new(Params {
        node_id: 9,
        ..Params::default()
    }) {
        Ok(store) => store,
        Err(_) => return,
    };

    for id in &admitted {
        let Ok(bundle) = sender.export(*id) else {
            continue;
        };

        // An exported bundle names a job and a scope path.
        assert!(!bundle.job.is_empty(), "an exported bundle names a job");

        let outcome = receiver.import(bundle.clone());
        assert!(outcome.is_ok(), "importing a bundle never fails");

        // A bundle that was adopted comes back with the same job and scope.
        if let Ok(ImportOutcome::Adopted { id, .. }) = outcome {
            let Ok(again) = receiver.export(id) else {
                continue;
            };
            assert_eq!(again.job, bundle.job, "the job survived the round trip");
            assert_eq!(again.scope, bundle.scope, "the scope survived the round trip");
            assert_eq!(again.lineage, bundle.lineage, "the lineage survived the round trip");
        }
    }

    assert!(receiver.scope_name(root).is_ok(), "the root scope survived");
});
