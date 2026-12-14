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

## Documentation and agent checks

Follow the mandatory [documentation maintenance rules](documentation.md#update-and-review) for coverage and relevance. Lint checks documentation against the branch base, including uncommitted changes.

The [Agent policy workflow](../../.github/workflows/agent-policy.yml) checks pull requests. Use the [context guide](context.md) to select guidance and inspect source.

## Build profile

`just build-dev` builds development binaries; `just build` builds release binaries. Outputs: `.target/`.

Profiles: `flow` for tests, `bench-fast` for interactive development/benchmarks, `release` for shipping, `vmtest` for NixOS tests. VM tests do not validate shipping builds.

Native cloud caches use canonical worktree paths. Symlink aliases reuse one cache; different worktrees stay isolated. Explicit `CARGO_TARGET_DIR` and `CARGO_BUILD_BUILD_DIR` settings preserve private measurement outputs.

`scripts/dev/seed-target` retries incomplete preparation and records the prepared revision. Busy Cargo caches are skipped; rerun after they unlock. The current shell hook can miss retries; invoke the script directly.
Running from a primary checkout root or selecting a private target skips bootstrap.

See `just --list`, `just tool` and the [Justfile](../../.justfile). `just bench` runs compositor benchmarks; see [profiling](profiling.md).
