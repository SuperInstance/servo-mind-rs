# Releasing

Releases are tagged commits that the `release` workflow publishes to
crates.io.

## Publishing by hand

Trusted publishing cannot create a crate, so the very first publish has to be
done by hand. `0.2.0` and `0.2.1` were published this way, from the
maintainer's machine:

1. Check the package: `cargo publish --dry-run`.
2. Log in: `cargo login` with a token from <https://crates.io/settings/tokens>
   (the `publish-update` scope is enough).
3. Publish: `cargo publish`.

The `release` workflow looks the tagged version up on crates.io and skips the
upload when it is already there, so tagging a hand-published version is safe.

## What is left before the workflow can publish

1. Create an environment called `publish` in the repository settings; the
   `release` workflow runs in it.
2. On crates.io, open the crate's settings and add the GitHub repository
   `SuperInstance/servo-mind-rs`, the workflow `release.yml` and the
   environment `publish` as a trusted publisher.
3. Once a tagged release publishes through the workflow, revoke the token.

## Every release

1. Update `CHANGELOG.md`: move the `Unreleased` entries under a new heading
   with the version and today's date, and leave `Unreleased` empty. Update
   the comparison links at the bottom.
2. Bump `version` in `Cargo.toml`.
3. Update the version mentioned in `docs/RESULTS.md` if the simulation
   numbers changed, after re-running the four `sim_*` examples.
4. Run the full local check:

   ```sh
   cargo test --all-features --no-fail-fast
   cargo test --no-default-features --no-fail-fast
   cargo clippy --all-targets --all-features -- -D warnings
   cargo fmt --all --check
   cargo test --all-features --doc            # includes every code block in book/
   for t in templates/*; do (cd "$t" && cargo test); done
   mdbook build book
   cargo publish --dry-run
   ```

5. Commit, tag, push:

   ```sh
   git commit -am "chore: release v0.2.0"
   git tag v0.2.0
   git push origin main v0.2.0
   ```

6. The `release` workflow authenticates to crates.io through trusted
   publishing (no stored token) and runs `cargo publish`. A version that is
   already on crates.io is skipped instead, so an old tag can be pushed
   without failing. Check the <https://docs.rs/servo-mind> build once it
   finishes.

## Semver before 1.0

Within `0.x`, an incompatible API change bumps the minor version and
everything else bumps the patch. `cargo-semver-checks` runs on every pull
request against the base branch and will fail the check on an accidental
breaking change.
