# Build and checks

Use the [development shell](README.md).

## Checks

| Command | Purpose |
| --- | --- |
| `just verdict` | Build/test affected code while iterating |
| `just check-docs` | Check Markdown links, headings, guide size and agent context |
| `just tool check-agent-context` | Validate guidance and agent entrypoints |
| `just tool check-docs-sync [--base REF]` | Check matching documentation updates |
| `just lint` | Format changed Rust; source checks/scoped Clippy |
| `just gate --changed` | Lint, affected tests, relevant journeys |
| `just gate` | Lint, all test crates, normal journeys |
| `just check` | Formatting, lints, packages, tests, journeys, release builds |
| `just full` | Uncached gate, extended journeys, NixOS VMs |

Broad changes select all crates; logs: `.target/logs/`.

Select: `just test-crates -p PACKAGE -- TEST_NAME`. [Testing](testing.md) covers journeys and hardware; `REDUCED` proves greeter boot.

Agent VM tests Files addresses, discovery, mount/authentication and GVfs.
The Network journey checks breadcrumbs, errors and cancellation, retaining screenshots
without SMB servers. Discovery/opening requires session verification. DE reliability
tests Polkit activation; WM reliability tests bounded agent recovery. Session tests
wait for graphical-session.target readiness.
Desktop tests compare blur history and cached pixels with complete lavapipe
refiltering; unavailable devices fail. Logs are retained.
Stress jobs retain failed and successful captures; export preserves workload errors.
Missing artifacts fail verification. Packages run all profiler tests,
including stage snapshots and control sockets.
`agent-vm-files-` and `agent-vm-wm-` branches preserve scoped lint logs and
formatting patches; formatting changes fail. Files-only Clippy reports package
diagnostics after dependency lint failures; scoped lint remains required.

## Documentation and agent checks

Follow [documentation maintenance](documentation.md#update-and-review). Lint checks documentation against branch base, including uncommitted changes.

[Agent policy](../../.github/workflows/agent-policy.yml) checks pull requests; [context](context.md) selects guidance.

## Build profile

`just build-dev` builds development binaries; `just build` builds release binaries. Outputs: `.target/`.

Profiles: `flow` for tests, `bench-fast` for development/benchmarks, `release` for shipping, `vmtest` for NixOS tests. VM tests do not validate shipping builds.

See [developer launcher preparation](launchers.md) for Nix, native cache identity, worktree seeding and sandbox dependencies.

See `just --list`, `just tool` and the [Justfile](../../.justfile). `just bench` runs compositor benchmarks; see [profiling](profiling.md).
