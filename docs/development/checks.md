# Build and checks

Pick the check for your change. Use the [development shell](README.md); probe it with `just doctor docs|journey|nix`. `(CI)` marks commands that [staging CI](ci.md) runs.

## Checks

While working:

- `just health`: static tree health, failures first
- `just lint-touched`: Clippy on changed crates
- `just affected [PATH...]`: pick tests, as `test-crates --changed` does
- `just verdict`: test affected code (CI)
- `just opt lint`: expire `opt!` switches
- `just smoke-de`: desktop smoke journeys (`stilra-dev de-smoke`)
- `just speed [FLAGS]`: dev-loop timings; `--session` costs each tool
- `just wait-for PATH [PATTERN] [TIMEOUT]`: wait for a file or pattern
- `just wait [--max-minutes N] [--until-file PATH]`: wait up to 10 min for changes

Docs and policy (these skip when nothing changed since they last passed):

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
- `just gate --changed`: lint, shipped programs, affected tests, journeys (CI)
- `just gate`: lint, shipped programs, all test crates, normal journeys, test list (CI)
- `bin/pre-review`: `stilra-dev gate`, `tools/devtools` tests, `stilra-dev package-source`, `bin/slowest`
- `just check`: formatting, lints, packages, tests, journeys, release builds (CI)
- `just full`: uncached gate, extended journeys, NixOS VMs (CI)

Logs go to `.target/logs/`. Harness edges and hosts are listed in `crates_tables.rs`.

## Build profile

`just build-dev` builds into `.target/`; `just build` makes a release. Builds, checks and tests use `dev`, benchmarks `bench-fast`, NixOS `vmtest`; VM tests exclude shipping builds. For stress-batch compiles: `STILRA_TEST_PROFILE=bench-fast just test-crates -p CRATE`. See [launchers](launchers.md) (`dev_launcher`) and the [Justfile](../../.justfile).
