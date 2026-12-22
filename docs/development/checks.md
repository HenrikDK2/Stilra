# Build and checks

Pick the check for your change. Use the [development shell](README.md); probe it with `just doctor docs|journey|nix`.

## Checks

`(CI)` marks commands that staging CI runs.

While working:

- `bin/run CMD`: Logged, bounded output ([devtools](devtools.md))
- `just health`: Static tree health, failures first
- `just lint-touched`: Clippy on changed crates
- `just affected [PATH...]`: Pick tests, same selector as `test-crates --changed`
- `just verdict`: Test affected code (CI)
- `just opt lint`: Expire `opt!` switches
- `just smoke-de`: Desktop smoke journeys (`stilra-dev de-smoke`)
- `just speed [FLAGS]`: Dev-loop timings; `--session` costs each tool
- `just wait-for PATH [PATTERN] [TIMEOUT]`: Wait for a file or pattern
- `just wait [--max-minutes N] [--until-file PATH]`: Wait up to 10 min for changes

Docs and policy:

- `just check-docs`: Hashes, docs, [harness](agent-harness.md), 400-word caps, `tools/perf/techniques.toml`
- `just tool check-docs-sync [--base REF]`: Docs coverage; `techniques.toml` exempt
- `just tool check-shaders [--write]`: SPIR-V matches GLSL
- `just tool check-dead-pub`: Unused `pub` fn/type
- `just tool check-structure`: `#[path]`, module layers
- `just tool check-vclock`: Real-time reads, stale exceptions
- `just tool check-build-shape`: Build, test and Clippy share `dev`, rustflags, linker, features

The `check-*` commands skip when nothing changed since they last passed.

Gates:

- `just prepush`: `stilra-dev prepush`
- `just lint`: Format changed Rust; source checks and scoped Clippy
- `just gate --changed`: Lint, affected tests, journeys (CI)
- `just gate`: Lint, all test crates, normal journeys (CI)
- `bin/pre-review`: `stilra-dev gate` plus `bin/slowest`
- `just check`: Formatting, lints, packages, tests, journeys, release builds (CI)
- `just full`: Uncached gate, extended journeys, NixOS VMs (CI)

Logs go to `.target/logs/`. More: [sharding](ci-performance.md), [caches](ci-cache.md), [testing](testing.md) (journeys, hardware), [agent tools](agent-tools.md), [scoped reads](context.md). Harness edges and hosts are listed in `crates_tables.rs`.

## CI

[CI triggers](README.md#ci-verification). `promote-staging` fast-forwards main after staging CI. [Fast](../../.github/workflows/fast.yml) checks `dev` pushes: fmt, Clippy, policy, affected tests, WM `unit` and the lint cache. The docs job runs `check-docs`, `check-harness` and `check-docs-sync --base origin/main`.

CI tests Files addresses, discovery and mounts. Desktop jobs cover Polkit, panel history and notifications. The repo-tools job tests `stilra-dev` and `tools/devtools/`. Session shards use Cachix.

[Documentation checks](documentation.md#update-and-review) include uncommitted work; [CI setup](../../.github/actions/setup/action.yml) installs `just`.

## Build profile

Build into `.target/` with `just build-dev`, or `just build` for release. Builds, checks and tests use `dev`; benchmarks use `bench-fast`; NixOS uses `vmtest`. VM tests exclude shipping builds. For stress-batch compiles: `STILRA_TEST_PROFILE=bench-fast just test-crates -p CRATE`.

See [launchers](launchers.md) (`dev_launcher`), the [Justfile](../../.justfile) and [profiling](profiling.md).
