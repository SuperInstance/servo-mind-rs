# Security policy

## Supported versions

| Version | Supported |
|---|---|
| 0.2.x | yes |

## Reporting a vulnerability

Please do not open a public issue for a security problem.

Use GitHub's private vulnerability reporting on this repository
(the **Security** tab, then **Report a vulnerability**). If you cannot use
that, email the maintainers at the address listed on the repository's
GitHub profile, with `servo-mind` in the subject line.

You will get an acknowledgement within three days and a fix or a plan within
two weeks for anything that is exploitable.

## What counts

The crate has no `unsafe` code, no network access, and no dependencies by
default. The kinds of problem that matter here are:

- any input that makes a public function panic;
- any way a store can produce an event log that it cannot replay;
- any way for a crafted event log to produce a store state the API could
  not have produced itself;
- a dependency advisory in the `serde` feature.

The first two are covered in part by the property tests
(`tests/properties.rs`): they throw random operations and random identifiers
at the store and check that the store's *own* log replays. They do not hand a
crafted log to `Store::replay`; crafted logs are covered by `tests/replay.rs`
and `tests/zz_replay_guard.rs`. A failing case with its seed is an ideal
report.

## Scope

`Rng` is a seeded generator for exploration and is documented as unfit for
security purposes; its predictability is a feature and not a vulnerability.
