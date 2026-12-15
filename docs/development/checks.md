# Build and checks

Use the [development shell](README.md).

## Checks

| Command | Purpose |
| --- | --- |
| `just verdict` | Build/test affected code |
| `just check-docs` | Check documentation and agent context |
| `just tool check-agent-context` | Validate guidance and entrypoints |
| `just tool check-docs-sync [--base REF]` | Check documentation coverage |
| `just lint` | Format changed Rust; source checks/scoped Clippy |
| `just gate --changed` | Lint, affected tests, relevant journeys |
| `just gate` | Lint, all test crates, normal journeys |
| `just check` | Formatting, lints, packages, tests, journeys, release builds |
| `just full` | Uncached gate, extended journeys, NixOS VMs |

Shared inputs select all crates and journeys. Cache hits recheck clean HEAD,
branch scope, environment and CPU settings before use and recording.
Logs: `.target/logs/`; see [CI measurements](ci-performance.md) and [cache decisions](ci-cache.md).

Focus with `just test-crates -p PACKAGE -- TEST_NAME`.
[Testing](testing.md) covers journeys and hardware; `REDUCED` proves greeter boot.

Agent VM tests Files addresses, discovery, mount/authentication and GVfs.
The Network journey checks breadcrumbs, errors and cancellation, retaining screenshots
without SMB servers. Discovery/opening requires session verification. DE reliability
covers desktop PRs (journeys, UI, portal picker), Polkit, panel history
and 1×/2× notifications with `fonts-noto-core` and `fonts-noto-mono`. See [CI triggers](README.md#ci-verification).
WM reliability tests bounded agent recovery.
Desktop compares cached blur pixels against full lavapipe refiltering.
Unavailable devices fail. Stress retains failed and successful captures without
masking errors. Missing artifacts fail. Packages run all profiler tests, including stage snapshots and control sockets.
`agent-vm-files-` and `agent-vm-wm-` branches retain scoped lint logs and patches;
formatting changes fail. Files-only Clippy supplements dependency lint failures.

## Documentation and agent checks

Follow [documentation maintenance](documentation.md#update-and-review); checks include uncommitted changes.
[Agent policy](../../.github/workflows/agent-policy.yml) uses checksum-verified,
version-pinned `just` for recipe fixtures. [Context](context.md) selects guidance.

## Build profile

`just build-dev` builds development binaries; `just build` builds release binaries.
Outputs: `.target/`. Profiles: `flow` for tests, `bench-fast` for development,
`release` for shipping, `vmtest` for NixOS tests. VM tests do not validate shipping builds.

[Launcher preparation](launchers.md) covers Nix, artifact identity, worktrees and
sandbox dependencies. See `just --list`, the [Justfile](../../.justfile) and [profiling](profiling.md).
