# Build and checks

Use the [development shell](README.md). Probe with `just doctor docs`, `journey` or `nix`.

## Checks

| Command | Purpose |
| --- | --- |
| `just tool check-plan` | Changed scope, dependencies, budgets and docs before caching |
| `just smoke-de` | Desktop smoke journeys |
| `just verdict` | Affected code (CI) |
| `just check-docs` | Documentation and context |
| `just tool check-agent-context` | Guidance and entrypoints |
| `just tool check-docs-sync [--base REF]` | Documentation coverage |
| `just lint` | Format changed Rust; source checks/scoped Clippy |
| `just gate --changed` | Lint, affected tests, relevant journeys (CI) |
| `just gate` | Lint, all test crates, normal journeys (CI) |
| `just check` | Formatting, lints, packages, tests, journeys, release builds (CI) |
| `just full` | Uncached gate, extended journeys, NixOS VMs (CI) |

`(CI)`: PR CI only.

Shared inputs select all crates and journeys. Cache hits require unchanged clean HEAD,
scope, environment and CPU.
Logs in `.target/logs/`. See [CI measurements](ci-performance.md) and [cache decisions](ci-cache.md).

`just test-crates -p PACKAGE -- TEST_NAME` targets tests.
[Testing](testing.md) covers journeys and hardware; `REDUCED` proves greeter boot.

Agent VM tests Files addresses, discovery, mount/authentication and GVfs.
Network journeys capture breadcrumbs, errors and cancellation offline. Discovery/opening requires session verification. DE reliability
covers desktop PRs (journeys, UI, portal picker), Polkit, panel history
and 1×/2× notifications with `fonts-noto-core` and `fonts-noto-mono`. See [CI triggers](README.md#ci-verification).
WM reliability tests bounded agent recovery.
Desktop compares cached blur pixels against full lavapipe refiltering.
Unavailable devices fail. Stress preserves captures and errors. Missing artifacts fail. Packages test profilers, stage snapshots and control sockets.
`agent-vm-files-` and `agent-vm-wm-` branches retain scoped lint logs and patches;
formatting changes fail. Files-only Clippy supplements dependency lint failures.

## Documentation

[Documentation checks](documentation.md#update-and-review) include uncommitted changes.
[Agent policy](../../.github/workflows/agent-policy.yml) uses checksum-verified,
version-pinned `just` for recipe fixtures. [Context](context.md) selects guidance.

## Build profile

Build into `.target/` with `just build-dev` or `just build` (release).
Tests use `flow`, development benchmarks `bench-fast` and NixOS tests `vmtest`.
VM tests exclude shipping builds.

[Launcher preparation](launchers.md) covers Nix, artifact identity, worktrees and
sandbox dependencies. See the [Justfile](../../.justfile) and [profiling](profiling.md).
