# Build and checks

Use the [development shell](README.md).

## Checks

| Command | Purpose |
| --- | --- |
| `just verdict` | Build/test affected code |
| `just check-docs` | Links, headings, guide size, agent context |
| `just tool check-agent-context` | Guidance and agent entrypoints |
| `just tool check-docs-sync [--base REF]` | Matching documentation updates |
| `just lint` | Format changed Rust; source checks/scoped Clippy |
| `just gate --changed` | Lint, affected tests, relevant journeys |
| `just gate` | Lint, all test crates, normal journeys |
| `just check` | Formatting, lints, packages, tests, journeys, release builds |
| `just full` | Uncached gate, extended journeys, NixOS VMs |

Broad changes select all crates. Logs live in `.target/logs/`.

`just test-crates -p PACKAGE -- TEST_NAME` filters tests. [Testing](testing.md) covers journeys, hardware and `REDUCED` greeter boot.

Agent VM tests Files addresses, discovery, mount/authentication and GVfs.
The Network journey checks breadcrumbs, errors and cancellation, retaining screenshots
without SMB servers. Discovery/opening requires session verification.
DE reliability covers Polkit activation, panel history and 1×/2× notification actions
on desktop PRs (including shared UI and portal picker) and `de-review-*` pushes.
Regressions install `fonts-noto-core` and `fonts-noto-mono`.
WM reliability tests bounded agent recovery. Session tests await graphical-session.target.
Desktop tests log blur history and cached pixel comparisons against full lavapipe
refiltering. Unavailable devices fail.
Stress jobs retain failed and successful captures; export preserves workload errors.
Missing artifacts fail verification. Packages run all profiler tests,
including stage snapshots and control sockets.
`agent-vm-files-` and `agent-vm-wm-` branches preserve scoped lint logs and
formatting patches; formatting changes fail. Files-only Clippy reports package
diagnostics after dependency lint failures; scoped lint remains required.

## Documentation and agent checks

Lint checks [documentation](documentation.md#update-and-review) against branch base, including uncommitted changes.

[Agent policy](../../.github/workflows/agent-policy.yml) checks pull requests; [context](context.md) selects guidance.

## Build profile

`just build-dev` (development) and `just build` (release) write to `.target/`.
Profiles include `flow` (tests), `bench-fast` (development/benchmarks), `release`
(shipping) and `vmtest` (NixOS tests). VM tests exclude shipping builds.

See [developer launcher preparation](launchers.md) for Nix, native cache identity, worktree seeding and sandbox dependencies.

`just --list`, `just tool`, [Justfile](../../.justfile) and [compositor benchmarks](profiling.md) (`just bench`).
