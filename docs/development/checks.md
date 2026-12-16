# Build and checks

Use the [development shell](README.md). Probe: `just doctor docs|journey|nix`.

## Checks

| Command | Purpose |
| --- | --- |
| `just tool check-plan` | Scope, dependencies, budgets, docs before caching |
| `just prepush` | Fast pre-push, no builds |
| `just smoke-de` | Desktop smoke journeys |
| `just affected [PATH...]` | Tests, journeys for a diff or paths |
| `just verdict` | Affected code (CI) |
| `just check-docs` | Documentation and context |
| `just tool check-agent-context` | Guidance and entrypoints |
| `just tool check-docs-sync [--base REF]` | Documentation coverage |
| `just tool check-build-shape` | Build, test, Clippy recipes share rustflags, linker, profile, test-switches; `dev-build` has none |
| `just lint` | Format changed Rust; source checks/scoped Clippy |
| `just gate --changed` | Lint, affected tests, journeys (CI) |
| `just gate` | Lint, all test crates, normal journeys (CI) |
| `just check` | Formatting, lints, packages, tests, journeys, release builds (CI) |
| `just full` | Uncached gate, extended journeys, NixOS VMs (CI) |

`(CI)`: PR CI.
`check-*` skip unchanged (`~/.cache/stilra`); `STILRA_CHECK_CACHE=0` reruns.

Shared inputs select everything. Cache hits need unchanged HEAD, scope, environment, CPU.
Logs: `.target/logs/`. See [CI measurements](ci-performance.md), [cache decisions](ci-cache.md).

[Testing](testing.md) covers journeys, hardware.

Agent VM tests Files addresses, discovery and mounts.
Network journeys capture breadcrumbs, errors, cancellation. DE reliability
covers desktop PRs (journeys, UI, portal picker), Polkit, panel history,
1×/2× notifications with `fonts-noto-core` and `fonts-noto-mono`. See [CI triggers](README.md#ci-verification).
WM reliability tests bounded agent recovery.
Desktop compares cached blur pixels with full lavapipe refiltering.
Unavailable devices and missing artifacts fail; stress preserves captures and errors. Packages test profilers, snapshots, sockets.
`agent-vm-files-` and `agent-vm-wm-` branches keep scoped lint logs, patches;
formatting changes fail. Files-only Clippy supplements dependency lint.

## Documentation

[Documentation checks](documentation.md#update-and-review) include uncommitted changes.
[Agent policy](../../.github/workflows/agent-policy.yml) uses verified, pinned `just` for fixtures. [Context](context.md) selects guidance.

## Build profile

Build into `.target/`: `just build-dev` or `just build` (release).
Tests use `flow`, benchmarks `bench-fast`, NixOS tests `vmtest`.
VM tests exclude shipping builds.

[Launcher setup](launchers.md) covers Nix, artifact identity, worktrees, sandbox dependencies. See [Justfile](../../.justfile) and [profiling](profiling.md).
