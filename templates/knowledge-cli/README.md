# knowledge-cli

A command-line recipe store built on [`servo-mind`](https://github.com/SuperInstance/servo-mind-rs).
Agents propose recipes for a job, use the strongest one, and record whether
it worked; the store ranks recipes by what happened and forgets the ones
that stop being useful. The store is a JSON file.

## Use it

```text
cargo run -- propose fix-flaky-test "isolate the test, then bisect the fixtures"
cargo run -- propose fix-flaky-test "rerun the test three times, then read the failure"
cargo run -- use fix-flaky-test
cargo run -- record fix-flaky-test --ok
cargo run -- list
cargo run -- sweep
```

Set `KNOWLEDGE_FILE` to choose where the store lives; the default is
`knowledge.json` in the current directory.

## Copy it into your project

1. Copy this directory and point the dependency at the published crate:

   ```toml
   [dependencies]
   servo-mind = { version = "0.2", features = ["serde"] }
   serde_json = { version = "1", features = ["float_roundtrip"] }
   ```

2. Keep `float_roundtrip` on. Without it `serde_json` parses floating-point
   numbers approximately, and a reloaded store's evidence can differ from the
   saved one in its last digit.
3. Replace `main`'s commands with your agent's operations. The shape to keep
   is: load, do one thing, save.
4. Run the tests: `cargo test`.

## What the gate means for a recipe store

A second recipe for a job is admitted only during the job's seed phase
(the first three recipes, by default) or when it names the recipe it
replaces. The command line does not have a way to name a replacement, so
after three recipes a new one is refused. Raise `seed_phase` in `load` if
you want a longer catalog.
