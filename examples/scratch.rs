#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    dead_code,
    missing_docs
)]
#[cfg(feature = "serde")]
use serde as _;
use servo_mind::{Candidate, FeedbackProcessor, Params, Rng, Servo, Store};
use {criterion as _, proptest as _, serde_json as _};
#[derive(Clone, Copy)]
struct Recipe {
    text: &'static str,
    rate: [f64; 2],
}
fn main() {
    let catalog = [
        Recipe {
            text: "rerun",
            rate: [0.55, 0.60],
        },
        Recipe {
            text: "isolate",
            rate: [0.90, 0.88],
        },
    ];
    let mut store = Store::<&'static str>::new(Params::default()).unwrap();
    let room = store.scope_from_names(&["api"]).unwrap();
    let agent = store.agent("coder");
    for r in catalog {
        store
            .admit(Candidate::new("fix", room, agent, r.text).pin())
            .unwrap();
    }
    let mut servo = Servo::new(FeedbackProcessor::default());
    let mut world = Rng::seed(21);
    let mut rng = Rng::seed(5);
    for task in 0..800usize {
        let recipe = match store.choose("fix", room, &mut rng) {
            Some(t) => *t.payload(),
            None => unreachable!(),
        };
        let rate = catalog.iter().find(|r| r.text == recipe).unwrap().rate[0];
        let ok = world.next_f64() < rate;
        let tile = store
            .candidates("fix", room)
            .into_iter()
            .find(|t| *t.payload() == recipe)
            .unwrap()
            .id();
        store.record_outcome(tile, ok).unwrap();
        if task % 50 == 49 {
            servo.cycle(&mut store).unwrap();
            let now = store.now();
            let row: Vec<String> = store
                .candidates("fix", room)
                .iter()
                .map(|t| {
                    format!(
                        "{}={:.2} (ev {:.1}, raw {}/{})",
                        t.payload(),
                        t.strength(store.params().retention, now),
                        t.evidence(store.params().retention, now).total(),
                        t.wins(),
                        t.losses()
                    )
                })
                .collect();
            println!("task {task}: {row:?}");
        }
    }
}
