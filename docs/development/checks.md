# Build and checks

Run from the repository root in the [development shell](README.md).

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

Broad changes can select all crates; logs: `.target/logs/`.

Focus with `just test-crates -p PACKAGE -- TEST_NAME`. [Testing](testing.md) covers journeys and hardware; `REDUCED` proves greeter boot.

Agent VM's desktop job tests Files addresses, discovery, mount/authentication
and GVfs. SMB discovery/opening needs session verification. The Network
dialog journey checks rendering/cancellation without a session bus, retains
screenshots and contacts no SMB server.
The desktop job also tests blur history and compares cached blur pixels with
complete refiltering on lavapipe; unavailable devices fail. Logs are retained.
Stress jobs retain captures separately, including failed runs. Export
preserves workload errors; missing capture artifacts fail verification.
`agent-vm-files-` and `agent-vm-wm-` branches preserve scoped lint logs and
formatting patches; formatting changes fail. Files-only Clippy reports package
diagnostics when dependency lint fails; it does not replace scoped lint.

## Documentation and agent checks

Follow [documentation maintenance](documentation.md#update-and-review). Lint checks documentation against the branch base, including uncommitted changes.

The [Agent policy workflow](../../.github/workflows/agent-policy.yml) checks pull requests; [context](context.md) selects guidance.

## Build profile

`just build-dev` builds development binaries; `just build` builds release binaries. Outputs: `.target/`.

Profiles: `flow` for tests, `bench-fast` for interactive development/benchmarks, `release` for shipping, `vmtest` for NixOS tests. VM tests do not validate shipping builds.

See [developer launcher preparation](launchers.md) for Nix preparation, native cache identity, worktree seeding and sandbox dependencies.

See `just --list`, `just tool` and the [Justfile](../../.justfile). `just bench` runs compositor benchmarks; see [profiling](profiling.md).
