# Build and checks

Use [development shell](README.md). Probe: `just doctor docs|journey|nix`. Every `just` recipe runs `stilra-dev` through `tools/scripts/dev/stilra-dev` (cached binary, background rebuild), never `cargo run`.

## Checks

| Command | Purpose |
| --- | --- |
| `just prepush` | Pre-push (`stilra-dev prepush`) |
| `tools/scripts/dev/q [-s] CMD` | Logged bounded view |
| `just health` | One process; failures first |
| `just lint-touched` | Clippy on changed crates |
| `just wait-for PATH [PATTERN] [TIMEOUT]` | Block until file or pattern |
| `just wait [--max-minutes N] [--until-file PATH]` | Foreground wait (max 10 min) for CI, origin or file change |
| `just smoke-de` | Desktop smoke journeys (`stilra-dev de-smoke`) |
| `just affected [PATH...]` | Test picker; same selector as `test-crates --changed` |
| `just opt lint` | Expire `opt!` switches |
| `just speed [FLAGS]` | Dev-loop timings; `--session` costs each tool |
| `just verdict` | Affected code (CI) |
| `just check-docs` | Hashes, docs, caps; pages 400, workflows 800; techniques (`tools/perf/techniques.toml`) |
| `just tool check-agent-context` | Guidance and entrypoints |
| `just tool check-docs-sync [--base REF]` | Docs coverage; techniques.toml exempt |
| `just tool check-shaders [--write]` | SPIR-V matches GLSL sources |
| `just tool check-build-shape` | Build, test, Clippy recipes share rustflags, linker, profile, test-switches; `dev-build` has none |
| `just lint` | Format changed Rust; source checks/scoped Clippy |
| `just gate --changed` | Lint, affected tests, journeys (CI) |
| `just gate` | Lint, all test crates, normal journeys (CI) |
| `just check` | Formatting, lints, packages, tests, journeys, release builds (CI) |
| `just full` | Uncached gate, extended journeys, NixOS VMs (CI) |

`(CI)`: staging push CI.
`check-*` skip unchanged (`STILRA_CHECK_CACHE=0` reruns). The dev wrapper rejects unknown `-p`. `session-*`: CI cache.

Logs `.target/logs/`, `tool ci-summary`. [CI sharding](ci-performance.md), [cache decisions](ci-cache.md).

[Testing](testing.md) covers journeys, hardware.

CI tests Files addresses, discovery, mounts; session shards pass as run artifacts. Stress ZIPs: `tools/vmtest/src/stress/archive.rs`.
Network journeys capture breadcrumbs, errors, cancellation. Desktop jobs cover Polkit, panel history,
1×/2× notifications, `fonts-noto-core`, `fonts-noto-mono`. [CI triggers](README.md#ci-verification).

## Documentation

[Documentation checks](documentation.md#update-and-review) include uncommitted changes.
The [CI setup action](../../.github/actions/setup/action.yml) installs pinned `just`.
Claude hooks and cloud scripts are `stilra-dev` commands. [Context](context.md) selects guidance.

## Build profile

Build into `.target/`: `just build-dev` or `just build` (release).
Tests `flow`, benchmarks `bench-fast`, NixOS tests `vmtest`.
Stress-batch compile: `STILRA_TEST_PROFILE=bench-fast just test-crates -p CRATE`.
VM tests exclude shipping builds.
[Launcher setup](launchers.md) (`dev_launcher`) covers Nix, artifact identity, worktrees, sandbox dependencies. [Justfile](../../.justfile) and [profiling](profiling.md).
