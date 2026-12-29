//! A model router built on `servo-mind`.
//!
//! The router keeps one job per kind of task and one tile per model. On each
//! request it asks the store which model to use, records whether the output
//! was accepted, and every so often runs housekeeping. Copy this crate,
//! replace [`Model`] and [`Task`] with your own, and wire `serve` into
//! whatever handles requests.

use servo_mind::{
    AgentId, Candidate, FeedbackProcessor, Params, ProbeTarget, Rng, ScopeId, Servo, Store,
};

/// The models on the catalog. Add yours here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Frontier,
    Mid,
    Small,
}

impl Model {
    /// Every model, in catalog order.
    pub const ALL: [Model; 3] = [Model::Frontier, Model::Mid, Model::Small];
}

/// How many requests between housekeeping runs.
const HOUSEKEEPING: usize = 100;
/// How long a model the sweep discredited stays out of the catalog.
const COOLDOWN: usize = 500;

/// A router backed by a store.
pub struct Router {
    /// The store. Public so an application can persist, inspect, or share it.
    pub store: Store<Model>,
    servo: Servo,
    rng: Rng,
    root: ScopeId,
    agent: AgentId,
    /// Models the sweep discredited, with the request they went out on.
    cooling: Vec<(String, Model, usize)>,
    requests: usize,
}

impl Router {
    /// A router with an empty store and the default parameters.
    ///
    /// The servo's retention range is capped at the default so that a healthy
    /// store does not build records so deep that it re-ranks slowly. Lower the
    /// cap if your providers change character often.
    pub fn new(seed: u64) -> Self {
        let processor = FeedbackProcessor::default().with_retention_range([0.95, 0.99]);
        let mut store = Store::new(Params {
            seed_phase: Model::ALL.len(),
            ..Params::default()
        })
        .expect("valid parameters");
        let root = store.root_scope();
        let agent = store.agent("router");
        Self {
            store,
            servo: Servo::new(processor),
            rng: Rng::seed(seed),
            root,
            agent,
            cooling: Vec::new(),
            requests: 0,
        }
    }

    /// Registers a kind of task. Call once per task before the first request.
    pub fn add_task(&mut self, task: &str) {
        self.seed(task, 0);
    }

    /// The model to use for `task`, chosen through the store.
    pub fn choose(&mut self, task: &str) -> Option<Model> {
        let mut tile = self
            .store
            .choose(task, self.root, &mut self.rng)
            .map(servo_mind::Tile::id);
        if tile.is_none() {
            self.seed(task, self.requests);
            tile = self
                .store
                .choose(task, self.root, &mut self.rng)
                .map(servo_mind::Tile::id);
        }
        tile.map(|tile| {
            *self
                .store
                .get(tile)
                .expect("a tile from the store")
                .payload()
        })
    }

    /// Records what happened when `task` was done with `model`, and runs
    /// housekeeping when it is due.
    pub fn record(&mut self, task: &str, model: Model, accepted: bool) {
        let tile = self
            .store
            .candidates(task, self.root)
            .into_iter()
            .find(|tile| *tile.payload() == model)
            .map(servo_mind::Tile::id);
        if let Some(tile) = tile {
            self.store
                .record_outcome(tile, accepted)
                .expect("the chosen tile is active");
        }
        self.requests += 1;
        if self.requests.is_multiple_of(HOUSEKEEPING) {
            self.maintain();
        }
    }

    /// Serve one request end to end. `accept` is the grader: it is given the
    /// model and returns whether the output was acceptable.
    pub fn serve(&mut self, task: &str, accept: impl FnOnce(Model) -> bool) -> Option<Model> {
        let model = self.choose(task)?;
        let accepted = accept(model);
        self.record(task, model, accepted);
        Some(model)
    }

    /// Housekeeping: the servo adjusts the store and sweeps, then the router
    /// answers the store's blind spots from its catalog.
    fn maintain(&mut self) {
        let cycle = self.servo.cycle(&mut self.store).expect("valid parameters");
        for tile in cycle.swept.discredited() {
            if let Some(tile) = self.store.get(*tile) {
                self.cooling
                    .push((tile.job().to_owned(), *tile.payload(), self.requests));
            }
        }
        self.cooling
            .retain(|(_, _, at)| self.requests - *at < COOLDOWN);

        // A job with one model has nothing to fall back on. Re-offer the rest.
        let uncontested: Vec<String> = self
            .store
            .blind_spots()
            .into_iter()
            .filter_map(|spot| match spot.target {
                ProbeTarget::Uncontested { job, .. } => Some(job),
                _ => None,
            })
            .collect();
        for task in uncontested {
            self.seed(&task, self.requests);
        }
    }

    /// Registers every catalog model for `task` that is not cooling.
    fn seed(&mut self, task: &str, request: usize) {
        for model in Model::ALL {
            let cooling = self
                .cooling
                .iter()
                .any(|(cooled, m, at)| cooled == task && *m == model && request - *at < COOLDOWN);
            if cooling {
                continue;
            }
            self.store
                .admit(Candidate::new(task, self.root, self.agent, model))
                .expect("valid identifiers");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A provider that works until `from`, then fails until `to`.
    fn world(request: usize, (from, to): (usize, usize)) -> impl Fn(Model) -> bool {
        move |model| model != Model::Frontier || !(from..to).contains(&request)
    }

    #[test]
    fn the_router_leaves_a_failing_provider_and_comes_back() {
        let mut router = Router::new(1);
        router.add_task("summarize");
        let mut switched = None;
        let mut back = None;
        for request in 0..2_000 {
            let model = router
                .serve("summarize", world(request, (300, 1_200)))
                .expect("a model");
            if (300..1_200).contains(&request) && model == Model::Mid && switched.is_none() {
                switched = Some(request - 300);
            }
            if request >= 1_200 && model == Model::Frontier && back.is_none() {
                back = Some(request - 1_200);
            }
        }
        let switched = switched.expect("the router stopped using the failing provider");
        assert!(
            switched < 400,
            "it moved within 400 requests of the outage, took {switched}"
        );
        let back = back.expect("the router tried the recovered provider again");
        assert!(
            back < 1_000,
            "and came back within 1,000 requests, took {back}"
        );
    }

    #[test]
    fn a_task_the_router_has_not_seen_is_filled_from_the_catalog_on_first_use() {
        let mut router = Router::new(2);
        assert!(
            router.store.candidates("translate", router.root).is_empty(),
            "nothing is registered yet"
        );
        assert!(
            router.choose("translate").is_some(),
            "and the first request seeds the catalog"
        );
        assert_eq!(
            router.store.candidates("translate", router.root).len(),
            Model::ALL.len()
        );
    }
}
