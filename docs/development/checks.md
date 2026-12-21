# Build and checks

Use [development shell](README.md). Probe: `just doctor docs|journey|nix`.

## Checks

| Command | Purpose |
| --- | --- |
| `just prepush` | Pre-push (`stilra-dev prepush`) |
| `bin/run CMD` | Logged bounded command ([devtools](devtools.md)) |
| `just health` | Failures first |
| `just lint-touched` | Clippy on changed crates |
| `just wait-for PATH [PATTERN] [TIMEOUT]` | File or pattern |
| `just wait [--max-minutes N] [--until-file PATH]` | Wait ≤10 min for changes |
| `just smoke-de` | Desktop smoke journeys (`stilra-dev de-smoke`) |
| `just affected [PATH...]` | Test picker, same selector as `test-crates --changed` |
| `just opt lint` | Expire `opt!` switches |
| `just speed [FLAGS]` | Dev-loop timings; `--session` costs each tool |
| `just verdict` | Affected code (CI) |
| `bin/pre-review` | Runner (`stilra-dev gate` + `bin/slowest`) |
| `just check-docs` | Hashes, docs, [harness](agent-harness.md), caps (400 words), `tools/perf/techniques.toml` |
| `just tool check-docs-sync [--base REF]` | Docs coverage; techniques.toml exempt |
| `just tool check-shaders [--write]` | SPIR-V matches GLSL |
| `just tool check-dead-pub` | Unused `pub` fn/type |
| `just tool check-vclock` | Real-time reads, stale exceptions |
| `just tool check-build-shape` | Build, test, Clippy share `dev`, rustflags, linker, features |
| `just lint` | Format changed Rust; source checks/scoped Clippy |
| `just gate --changed` | Lint, affected tests, journeys (CI) |
| `just gate` | Lint, all test crates, normal journeys (CI) |
| `just check` | Formatting, lints, packages, tests, journeys, release builds (CI) |
| `just full` | Uncached gate, extended journeys, NixOS VMs (CI) |

`(CI)`: staging CI; promote-staging fast-forwards main.
[Fast](../../.github/workflows/fast.yml) checks dev pushes (fmt, Clippy, policy, affected tests, WM `unit`, lint cache). The docs job runs `check-docs`, `check-harness` and `check-docs-sync --base origin/main`.
`check-*` skip unchanged.

Logs `.target/logs/`. [Sharding](ci-performance.md), [caches](ci-cache.md).

[Testing](testing.md): journeys, hardware.

CI tests Files addresses, discovery, mounts; session shards use Cachix.
Desktop jobs cover Polkit, panel history, notifications; repo-tools `stilra-dev` and `tools/devtools/`. [CI triggers](README.md#ci-verification).

## Documentation

[Documentation checks](documentation.md#update-and-review) include uncommitted work; [CI setup](../../.github/actions/setup/action.yml) installs `just`. See [devtools](devtools.md), [agent tools](agent-tools.md) and [scoped reads](context.md).

## Build profile

Build into `.target/`: `just build-dev` or `just build` (release).
Builds, checks, tests use `dev`; benchmarks `bench-fast`, NixOS `vmtest`.
Stress-batch compile: `STILRA_TEST_PROFILE=bench-fast just test-crates -p CRATE`.
VM tests exclude shipping builds.
[Launcher setup](launchers.md) (`dev_launcher`) covers Nix, artifact identity, worktrees, sandbox dependencies. [Justfile](../../.justfile) and [profiling](profiling.md).

Harness edges and hosts: `crates_tables.rs`.
