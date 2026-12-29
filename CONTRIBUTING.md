# Contributing

Thank you for helping. This document explains how the repository is laid
out, how to run everything, and what a change needs to be accepted.

## Prerequisites

- Rust 1.88 or later (`rustup` installs the stable toolchain).
- `rustfmt` and `clippy` components: `rustup component add rustfmt clippy`.

## Lay of the land

| Path | What lives there |
|---|---|
| `src/` | the crate. One module per mechanism; each module's documentation explains the mechanism and links to the theory. |
| `src/doc/overview.md` | the long-form guide, included in the crate's docs. |
| `tests/` | integration tests, one file per mechanism, plus `properties.rs` for property tests and `no_std.rs`. |
| `examples/` | walkthroughs, four complete programs (`router`, `recipes`, `fleet_exchange`, `persistence`), and the four `sim_*` simulations. `examples/common` is the simulation harness. |
| `book/` | the tutorial, eight chapters. Every Rust code block in it is a doctest on the library. |
| `templates/` | two crates to copy and rename, each with its own test and README. Not part of the published package. |
| `benches/` | criterion benchmarks for the store's hot paths. |
| `docs/` | `THEORY_MAP.md` (essay idea to mechanism to test), `DESIGN.md` (usage decisions, with examples that are compiled as tests), `RESULTS.md` (simulation results), `PORTING.md`, and `adr/` (decision records). |

## Everyday commands

```sh
cargo test --all-features --no-fail-fast   # everything, including README and docs examples
cargo test --no-default-features           # proves the crate needs no features
cargo test --test properties               # property tests; PROPTEST_CASES=3000 for a deeper run
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --all --check
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
cargo run --release --example sim_feedback # any of the four simulations
cargo bench --bench store
```

The Rust examples in `README.md`, `docs/DESIGN.md`, `book/`, and every module are
compiled and run by `cargo test`. If you change an example in a document,
run the tests; they will tell you if it stopped being true.

## What a change needs

1. **Tests that would fail without it.** For a bug, the test first; the
   property tests are good at finding inconsistencies between the live code
   paths and replay, so add a case there if the bug is of that kind.
2. **Documentation.** Every public item is documented (`missing_docs` is a
   warning and CI denies warnings). Fallible functions have an `# Errors`
   section. The documentation says what is *checked* and what is *assumed*.
3. **A decision record** when the change alters a decision in `docs/adr/`,
   or adds a new one of the same weight. Add a new file; do not rewrite an
   accepted record.
4. **Simulation results updated** if the change affects the store's
   behaviour. Re-run the four `sim_*` examples and update the tables in
   `docs/RESULTS.md`, including when a result stops supporting the theory.
5. **A changelog entry** under `Unreleased` in `CHANGELOG.md`.

## Commit messages

Use [Conventional Commits](https://www.conventionalcommits.org/): a type
(`feat`, `fix`, `docs`, `test`, `refactor`, `chore`), an optional scope, and
a short description in the imperative. Breaking changes add
`BREAKING CHANGE:` in the footer.

## Versioning

The crate is pre-1.0. Within `0.x`, the minor version is the "major":
incompatible API changes bump `0.x` to `0.(x+1)`, and additions and fixes
bump the patch. CI runs `cargo-semver-checks` on pull requests so an
accidental breaking change is caught before review. See `docs/RELEASE.md`
for the release procedure.

## Questions and ideas

Open a discussion for anything that is not yet a change: a use case the
crate does not cover, a result you got from the simulations, or a part of
the theory you think is mapped wrongly. That last kind is especially
welcome; the theory map is a claim and can be wrong.
