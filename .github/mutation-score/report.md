# Mutation score (CLI arguments)

Measured locally on 2026-12-13 UTC at [32b2c4dae6c019fb7d3d94220dac842159a79a66](https://github.com/yungSNAT/HadesHelm/commit/32b2c4dae6c019fb7d3d94220dac842159a79a66) · [src/cli/args.rs](https://github.com/yungSNAT/HadesHelm/blob/32b2c4dae6c019fb7d3d94220dac842159a79a66/src/cli/args.rs).

**0.0%** from 0 caught, 2 missed and 0 timed out. Excluded for compilation errors in the mutated source · 7.

Selected tests passed in both the clean run and the baseline · 2.

| Mutation | Outcome |
| --- | --- |
| `src/cli/args.rs:367:9: replace SelectionArgs::selection -> Selection with Default::default()` | MissedMutant |
| `src/cli/args.rs:377:5: replace parse_lever -> Result<Lever, String> with Ok(Default::default())` | Unviable |
| `src/cli/args.rs:384:5: replace parse_date -> Result<Date, String> with Ok(Default::default())` | MissedMutant |
| `src/cli/args.rs:392:5: replace parse_named -> Result<T, String> with Ok(Default::default())` | Unviable |
| `src/cli/args.rs:396:5: replace parse_kind -> Result<Kind, String> with Ok(Default::default())` | Unviable |
| `src/cli/args.rs:403:5: replace parse_status -> Result<tracker::Status, String> with Ok(Default::default())` | Unviable |
| `src/cli/args.rs:412:5: replace parse_reason -> Result<tracker::Reason, String> with Ok(Default::default())` | Unviable |
| `src/cli/args.rs:419:5: replace parse_withdrawn -> Result<tracker::Withdrawn, String> with Ok(Default::default())` | Unviable |
| `src/cli/args.rs:423:5: replace parse_channel -> Result<ChannelKind, String> with Ok(Default::default())` | Unviable |

Rust mutation score v1 uses 100 × caught / (caught + missed + timed out), rounded down to one decimal place. No viable mutants gives N/A. Only the named production file is in scope. No extra exclusions.

## Reproduce the measurement

Use a disposable checkout of the measured commit on Linux x86-64 with Rust 1.99.1 and cargo-mutants 27.1.0. The run used default features and offline dependencies.

~~~sh
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_TERM_COLOR=never RUST_TEST_THREADS=1
cargo test --locked -p hadeshelm --test=cli usage
cargo mutants --no-config --no-shuffle --package hadeshelm --file src/cli/args.rs --cargo-arg=--locked --cargo-arg=--test=cli --cargo-test-arg=usage --jobs 1 --timeout 90
~~~

## Updates

This is the last verified result for the scope above. To refresh it, run the manual mutation workflow on the default branch, check the evidence and submit the report and badge together for review. A failed run leaves the last verified result in place.
