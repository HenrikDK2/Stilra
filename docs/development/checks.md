# Build and checks

Use [development shell](README.md). Probe: `just doctor docs|journey|nix`.

## Checks

| Command | Purpose |
| --- | --- |
| `just prepush` | Pre-push (`stilra-dev prepush`) |
| `tools/scripts/dev/q [-s] CMD` | Logged bounded view |
| `just health` | Static checks, failures first |
| `just lint-touched` | Clippy on changed crates |
| `just wait-for PATH [PATTERN] [TIMEOUT]` | Block until file or pattern |
| `just wait [--max-minutes N] [--until-file PATH]` | Foreground wait, max 10 min, for a staging/dev CI run change, origin move or file |
| `just smoke-de` | Desktop smoke journeys (`stilra-dev de-smoke`) |
| `just affected [PATH...]` | Test picker for diffs or paths |
| `just opt lint` | Expire `opt!` switches |
| `just verdict` | Affected code (CI) |
| `just check-docs` | Docs, context, caps; pages 400, workflows 800; technique registry (`tools/perf/techniques.toml`) |
| `just tool check-agent-context` | Guidance and entrypoints |
| `just tool check-docs-sync [--base REF]` | Docs coverage; techniques.toml exempt |
| `just tool check-build-shape` | Build, test, Clippy recipes share rustflags, linker, profile, test-switches; `dev-build` has none |
| `just lint` | Format changed Rust; source checks/scoped Clippy |
| `just gate --changed` | Lint, affected tests, journeys (CI) |
| `just gate` | Lint, all test crates, normal journeys (CI) |
| `just check` | Formatting, lints, packages, tests, journeys, release builds (CI) |
| `just full` | Uncached gate, extended journeys, NixOS VMs (CI) |

`(CI)`: staging push CI. Test stand-ins: Rust `launch-fixture-*`, `bench-fixture-*`.
`check-*` skip unchanged (`STILRA_CHECK_CACHE=0` reruns). The dev wrapper rejects unknown `-p`. `session-*`: CI cache.

Cache hits need unchanged HEAD, scope, environment.
Logs `.target/logs/`, `tool ci-summary`. See [CI sharding](ci-performance.md), [cache decisions](ci-cache.md).

[Testing](testing.md) covers journeys, hardware. WM reliability uses Nix Mesa.

Agent VM tests Files addresses, discovery, mounts; sessions shard; the four session-closure shards reach the session job as same-run artifacts (not the Actions cache, whose key embeds the path). Stress ZIPs: `tools/vmtest/src/stress/archive.rs`.
Network journeys capture breadcrumbs, errors, cancellation. DE reliability covers desktop changes (journeys, UI, portal picker), Polkit, panel history,
1×/2× notifications with `fonts-noto-core` and `fonts-noto-mono`. See [CI triggers](README.md#ci-verification).

## Documentation

[Documentation checks](documentation.md#update-and-review) include uncommitted changes.
[Agent policy](../../.github/workflows/agent-policy.yml) uses pinned `just`.
Claude hooks and cloud scripts are `stilra-dev` commands. [Context](context.md) selects guidance.

## Build profile

Build into `.target/`: `just build-dev` or `just build` (release).
Tests use `flow`, benchmarks `bench-fast`, NixOS tests `vmtest`.
One compile with stress-batch: `STILRA_TEST_PROFILE=bench-fast just test-crates -p CRATE`.
VM tests exclude shipping builds.
[Launcher setup](launchers.md) (`dev_launcher`) covers Nix, artifact identity, worktrees, sandbox dependencies. See [Justfile](../../.justfile) and [profiling](profiling.md).
