# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.1] - 2026-12-29

### Fixed

- The quick start in `README.md` asked for `servo-mind = "0.1"`, which does not
  resolve now that `0.2.0` is on crates.io. It asks for `"0.2"`.
- `CHANGELOG.md` had lost the heading of the `0.1.0` section and carried two
  conflicting `[Unreleased]` link definitions.

### Added

- A CI status badge in `README.md`.

### Changed

- The `release` workflow looks the tagged version up on crates.io and skips the
  upload when it is already published, so tagging a hand-published version
  cannot fail the workflow.
- Dependabot no longer proposes updates for the pinned MSRV toolchain, which
  changes with `rust-version` and not on its own.
- `docs/RELEASE.md` records how `0.2.0` and `0.2.1` were published and what is
  left before the workflow can publish on its own.

## [0.2.0] - 2026-12-29

A release shaped by building real programs on the crate. Every change below
was found by one of the new examples, the tutorial, or the templates.

### Added

- `Store::choose`: the read half of the loop every deployment runs. It
  returns the strongest active tile, or with probability `explore_rate` a
  random one.
- `Store::compact` and `Event::Checkpoint`: replace the log with the store's
  current state without changing the store. A compacted log replays exactly.
- Tile exchange: `Store::export` packs a tile into a `TileBundle` with its
  record and lineage; `Store::import` offers it to the gate and reports an
  `ImportOutcome`.
- `Params::node_id` and `Tile::lineage`, so copies of a tile share the
  lineage of the store that found it and `Convergence` can count independent
  discoveries across a fleet.
- `ProbeTarget::Uncontested`: a job with exactly one active tile is reported
  as a blind spot, with a `Hunger` weight for it.
- `FeedbackProcessor::with_retention_range` and `with_explore_range`.
- `Store::scope_from_names`, for addressing a room with string literals.
- `Tile::lower_bound`, the pessimistic end of a tile's credible interval,
  for applications that want a more conservative order than the store's.
- `Store::default`, `Store::summary`, `Display` for `Rejection`, `Path`,
  `Status`, `Cause`, `TileKind`, and `SweepReport`.
- A tutorial (`book/`), eight chapters whose code blocks are tested with the
  crate; four new examples (`router`, `recipes`, `fleet_exchange`,
  `persistence`); two templates (`templates/router-agent`,
  `templates/knowledge-cli`); and six end-to-end scenario tests.

### Changed

- **Evidence evaporates on every tick, whether or not a tile is in use.**
  Previously a tile's record only faded while it was unused, so a tile in
  constant use never forgot anything: it needed one failure for every past
  success before it lost rank. Each outcome now deposits one unit and every
  tick removes a share of all of it, so a tile's record covers about
  `1 / (1 - retention)` recent outcomes. The simulations were re-run and
  `docs/RESULTS.md` reports the new numbers.
- **The seed phase is counted per job.** `seed_phase` is now the number of
  tiles for each job that are admitted without naming what they beat. It was
  counted per store, which rejected the alternatives of every job after the
  first three admissions in the store.
- **Importing a bundle that matches an active local tile changes nothing.**
  The importer used to add the bundle's record to the local tile. A copy is
  not evidence: another store's wins were earned in another store's world.
  The outcome is now `ImportOutcome::Restated`.
- `Tile` no longer implements `Eq`, because it now holds evaporated evidence
  as floating-point numbers.

## [0.1.0]

### Added

- `Store`: an event-sourced, deterministic store of tiles with scopes and
  agents; `replay` rebuilds a store exactly from its log.
- The gate: `admit` and `preview` with four admission routes (seed, vacancy,
  falsification, rediscovery) and reason-coded rejections.
- Evidence: `Beta` records with a uniform prior, Wilson credible intervals,
  and geometric evaporation.
- The sweep: evidence-based removal as stale or discredited, with pinned
  tiles protected and tombstones retained.
- The servo: `FeedbackProcessor` and `Servo` adjust retention and exploration
  at epoch boundaries in bounded steps.
- Probing: blind spots of three kinds, a `Desire` trait, the built-in
  `Hunger`, and a seeded `Prober`.
- Convergence: `Convergence` counts independent lineages rather than agents.
- Folding: `fold` a scope into a pinned tile in its parent; `unfold` it back.
- `serde` feature for every public type and the event log.
- Property tests, a `no_std` test, and four deterministic simulations that
  test the theory's claims; results are in `docs/RESULTS.md`.

[Unreleased]: https://github.com/SuperInstance/servo-mind-rs/compare/v0.2.1...HEAD
[0.2.1]: https://github.com/SuperInstance/servo-mind-rs/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/SuperInstance/servo-mind-rs/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/SuperInstance/servo-mind-rs/releases/tag/v0.1.0
