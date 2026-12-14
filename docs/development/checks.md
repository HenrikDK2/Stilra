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

Focus with `just test-crates -p PACKAGE -- TEST_NAME`. [Testing](testing.md) covers journeys, authentication, locking and hardware; `REDUCED` only proves greeter boot.

The Agent VM desktop job runs Files network-address, discovery, mount/authentication
and GVfs device tests. These isolated fixtures check protocol and UI state;
discovering and opening a real SMB server still needs session verification.
The Network dialog journey checks rendering and cancellation with an unavailable
session bus and preserves screenshots; it does not contact an SMB server.
Branches beginning with `agent-vm-files-` also run scoped lint and preserve its
log and formatting patch; a formatting change fails that check.
An additional Files-only Clippy run reports package diagnostics when dependency
lint fails; it does not replace the scoped lint gate.

## Documentation and agent checks

Follow the mandatory [documentation maintenance rules](documentation.md#update-and-review) for coverage and relevance. Lint checks documentation against the branch base, including uncommitted changes.

The [Agent policy workflow](../../.github/workflows/agent-policy.yml) checks pull requests. Use the [context guide](context.md) to select guidance and inspect source.

## Build profile

`just build-dev` builds development binaries; `just build` builds release binaries. Outputs: `.target/`.

Profiles: `flow` for tests, `bench-fast` for interactive development/benchmarks, `release` for shipping, `vmtest` for NixOS tests. VM tests do not validate shipping builds.

See [developer launcher preparation](launchers.md) for Nix preparation, native cache identity, worktree seeding and sandbox dependencies.

See `just --list`, `just tool` and the [Justfile](../../.justfile). `just bench` runs compositor benchmarks; see [profiling](profiling.md).
