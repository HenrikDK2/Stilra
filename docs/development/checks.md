# Build and checks

Run these commands from the repository root in the [development environment](dev-shell.md).

## Checks

| Command | When to use it |
| --- | --- |
| `just verdict` | Build and test the code affected by your current changes. |
| `just check-docs` | Check a Markdown-only change. |
| `just tool check-agent-context` | Validate required guidance and agent entrypoints. |
| `just tool check-docs-sync [--base REF]` | Check that code changes include a documentation update. |
| `just lint` | Format changed Rust and run source checks and scoped Clippy. |
| `just gate --changed` | Run lint, affected tests and relevant desktop journeys. |
| `just gate` | Run lint, all test crates and the normal desktop journeys. |
| `just check` | Run formatting, lints, package checks, tests, journeys and release builds. |
| `just full` | Run the uncached gate, extended journeys and NixOS VM tests. |

Start with `just verdict` while iterating. Broader build or tooling changes can select all crates. Logs are written under `.target/logs/`.

For a focused test, use `just test-crates -p PACKAGE -- TEST_NAME`. See [journeys](../testing/journey.md) for desktop tests and [VM testing](../testing/journey-nixos-vm.md) for login and lock coverage. A VM result marked `REDUCED` only proves that the greeter boots.

## Documentation and agent checks

`just check-docs` also validates agent context. Lint checks documentation updates against the branch base, including uncommitted changes. Code, build, config and test changes need relevant docs; use the [development log](development-log.md) for internal changes.

The [Agent policy workflow](../../.github/workflows/agent-policy.yml) runs these checks on pull requests. The [agent workflow](agent-workflow.md) explains context loading and review; passing checks still requires a review of the documentation's relevance.

## Build profile

`just build-dev` makes a development build; `just build` builds release binaries. Outputs go under `.target/`.

Tests use the `flow` profile. Interactive development sessions and benchmarks use `bench-fast`; shipping builds use `release`. NixOS tests use `vmtest`, which does not validate the shipping release build.

## More commands

Use `just --list` for the full list and `just tool` for individual repository checks. `just bench` runs compositor benchmarks; [profiling](../architecture/profiler.md) helps investigate performance issues.

Command definitions live in the [Justfile](../../.justfile).
