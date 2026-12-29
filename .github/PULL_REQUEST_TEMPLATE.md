## What this changes

<!-- One or two sentences a reader who has not seen the code can understand. -->

## Why

<!-- The problem, the decision record if there is one, and any alternative you rejected. -->

## How it was checked

- [ ] Tests that fail without the change
- [ ] `cargo test --all-features --no-fail-fast`
- [ ] `cargo clippy --all-targets --all-features -- -D warnings`
- [ ] `cargo fmt --all --check`
- [ ] Documentation updated, including a `CHANGELOG.md` entry
- [ ] If behaviour changed: `sim_*` examples re-run and `docs/RESULTS.md` updated

## Anything a reviewer should look at closely

<!-- Property tests, numerical code, or a place where you were unsure. -->
