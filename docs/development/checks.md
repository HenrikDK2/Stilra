# Build and checks

Check the [shell](README.md) with `just doctor docs|journey|nix`. [Staging](ci.md) runs dedicated jobs for workspace tests, desktop journeys, policy, packaging and KVM session and sharing tests. Local recipes combine these checks differently.

## Checks

- `just health`: static tree health, failures first
- `just lint-touched`: Clippy on changed crates
- `just affected [PATH...]`: test affected crates
- `just verdict`: test affected code
- `just opt lint`: expire `opt!` switches
- `just smoke-de`: desktop smoke journeys (`stilra-dev de-smoke`)
- `just speed [FLAGS]`: dev-loop timings; `--session` costs each tool
- `just wait-for PATH [PATTERN] [TIMEOUT]`: wait for a file or pattern
- `just wait [--max-minutes N] [--until-file PATH]`: wait up to 10 min for changes

Docs and policy (unchanged passes are cached):

- `just check-docs`: hashes, docs, [harness](agent-harness.md), 400-word caps, `tools/perf/techniques.toml`
- `just tool check-docs-sync [--base REF]`: docs coverage, uncommitted work included; `techniques.toml` exempt
- `just tool check-shaders [--write]`: SPIR-V matches GLSL
- `just tool check-dead-pub`: unused `pub` fn/type
- `just tool check-structure`: `#[path]`, module layers
- `just tool check-span-map`: profiler spans name existing functions
- `just tool check-vclock`: real-time reads, stale exceptions
- `just tool check-shipped`: every program with the release compiler and its own features
- `just tool check-test-list`: every test function runs; every CI test filter term matches
- `just tool check-build-shape`: build, test and Clippy share `dev`, rustflags, linker, features

Gates:

- `just prepush`: `stilra-dev prepush`
- `just lint`: format changed Rust; source checks and scoped Clippy
- `just gate --changed`: lint, shipped programs, affected tests, journeys
- `just gate`: lint, shipped programs, all test crates, normal journeys, test list
- `just pre-review`: `stilra-dev gate`, `tools/devtools` tests, `stilra-dev package-source`, `just slowest`
- `just check`: formatting, lints, packages, tests, journeys, release builds
- `just full`: uncached gate, extended journeys, NixOS VMs

Verdicts wait for host tool rebuilds. Missing inputs or concurrent source changes invalidate a refresh. Logs go to `.target/logs/`. [Developer tools](devtools.md) covers log retention and timing validation. Harness edges and hosts: `crates_tables.rs`.

## Build profile

`just build-dev` builds into `.target/`. `just build` builds release programs and developer tools without fixture binaries. Builds, checks and tests use `dev`, benchmarks `bench-fast`, and NixOS `vmtest`. VM tests exclude shipping builds. Match stress-batch with `STILRA_TEST_PROFILE=bench-fast just test-crates -p CRATE`. See [launchers](launchers.md) (`dev_launcher`) and the [Justfile](../../.justfile).
