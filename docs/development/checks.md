# Build and checks

Check the [shell](README.md) with `just doctor docs|journey|nix`. [Staging](ci.md) runs `(CI)` commands.

## Checks

- `just health`: static tree health, failures first
- `just lint-touched`: Clippy on changed crates
- `just affected [PATH...]`: test affected crates
- `just verdict`: test affected code (CI)
- `just opt lint`: expire `opt!` switches
- `just smoke-de`: desktop smoke journeys (`stilra-dev de-smoke`)
- `just speed [FLAGS]`: isolated dev-loop timings; `--session` costs each tool
- `just wait-for PATH [PATTERN] [TIMEOUT]`: wait for a file or pattern
- `just wait [--max-minutes N] [--until-file PATH]`: wait up to 10 min for changes

Docs and policy (unchanged passes are cached):

- `just check-docs`: hashes, docs, 400-word caps, `tools/perf/techniques.toml`
- `just tool check-docs-sync [--base REF]`: all uncovered paths and owning guides, including uncommitted changes (`techniques.toml` exempt)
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
- `just pre-review`: `stilra-dev gate`, `tools/devtools` tests, `stilra-dev package-source`, `just slowest`
- `just check`: formatting, lints, packages, tests, journeys, release builds (CI)
- `just full`: uncached gate, extended journeys, NixOS VMs (CI)

[Log retention and timing validation](devtools.md) for `.target/logs/`. Test dependencies and hosts: `crates_tables.rs`.

## Test inventory

At `395f0ea57`, workspace nextest listed 6,256 tests across 291 suites with `stilra-sys/test-switches`. Seven product binaries and ten libraries still listed zero tests with all features and without defaults. Keep discovery for future cases. Empty suites never earn cached passes. Files journeys run uncached. Cacheable products must match the requested profile.

Wallpaper JPEG fixtures require exact filenames.

## Build profile

`just build-dev` builds into `.target/`. `just build` makes a release. Builds, checks and tests use `dev`, benchmarks `bench-fast`, and NixOS `vmtest`. VM tests exclude shipping builds. Match stress-batch with `STILRA_TEST_PROFILE=bench-fast just test-crates -p CRATE`. See [launchers](launchers.md) (`dev_launcher`) and the [Justfile](../../.justfile).
