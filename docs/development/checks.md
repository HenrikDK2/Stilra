# Build and checks

[Shell](README.md) diagnostics: `just doctor docs|journey|nix`. [Staging](ci.md) separates tests, journeys, policy, packaging and KVM session/sharing jobs.

## Checks

- `just health`: static tree health, failures first
- `just lint-touched`: Clippy on changed crates
- `just affected [PATH...]`: test affected crates
- `just verdict`: test affected code
- `just opt lint`: expire `opt!` switches
- `just smoke-de`: desktop smoke journeys (`stilra-dev de-smoke`)
- `just speed [FLAGS]`: dev-loop timings; `--session` costs each tool
- `just wait-for PATH [PATTERN] [TIMEOUT]`: await file or pattern
- `just wait [--max-minutes N] [--until-file PATH]`: await changes (10 minutes)

Docs and policy (unchanged passes are cached):

- `just check-docs`: hashes, docs, 400-word caps, `tools/perf/techniques.toml`
- `just tool check-docs-sync [--base REF]`: uncovered paths and guides, including uncommitted changes (`techniques.toml` exempt)
- `just tool check-shaders [--write]`: SPIR-V matches GLSL
- `just tool check-dead-pub`: unused public items
- `just tool check-structure`: paths, layers
- `just tool check-span-map`: profiler span names
- `just tool check-vclock`: clock reads, exceptions
- `just tool check-shipped`: release compiler, per-program features
- `just tool check-test-list`: every test function runs; CI filter terms match
- `just tool check-build-shape`: build, test and Clippy share profile, flags, linker, features; `.nix` paths

Gates:

- Dev fast CI checks quality for the pushed range and the `origin/main` merge base when different, catching cumulative staging failures.
- `just prepush`: `stilra-dev prepush`
- `just lint`: format changed Rust; source checks, scoped Clippy
- `just gate --changed`: lint, shipped programs, affected tests and journeys
- `just gate`: lint, shipped programs, all tests, normal journeys, test list
- [`just slowest --record missing`](agent-tools.md): add unrecorded journeys
- `just pre-review`: gate, devtools tests, package-source, slowest
- `just check`: formatting, lints, packages, tests, journeys, release builds
- `just full`: uncached gate, extended journeys, NixOS VMs

Verdicts wait for tool rebuilds. Missing inputs or concurrent edits invalidate refreshes. [Logs and timing validation](devtools.md). Test dependencies and hosts: `crates_tables.rs`.

## Test inventory

Nextest (`395f0ea57`, `stilra-sys/test-switches`): 6,256 tests, 291 suites. Seven binaries and ten libraries stayed empty with all features and without defaults. Keep discovery. Never cache empty suites, Files journeys or mismatched profiles.

Wallpaper JPEG fixtures require exact filenames.

## Build profile

`just build-dev` uses `.target/`; `just build` builds release programs and tools without fixtures. Builds, checks and tests use `dev`, benchmarks `bench-fast`, NixOS `vmtest`. VM tests exclude shipping builds. Launcher repairs stay within `stilra-host`. Match stress-batch with `STILRA_TEST_PROFILE=bench-fast just test-crates -p CRATE`. See [launchers](launchers.md) and the [Justfile](../../.justfile).
