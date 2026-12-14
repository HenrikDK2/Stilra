# Build and checks

Run these commands from the repository root in the [development environment](dev-shell.md).

## Checks

| Command | When to use it |
| --- | --- |
| `just verdict` | Build and test the code affected by your current changes. |
| `just check-docs` | Check a Markdown-only change. |
| `just lint` | Format changed Rust and run source checks and scoped Clippy. |
| `just gate --changed` | Run lint, affected tests and relevant desktop journeys. |
| `just gate` | Run lint, all test crates and the normal desktop journeys. |
| `just check` | Run formatting, lints, package checks, tests, journeys and release builds. |
| `just full` | Run the uncached gate, extended journeys and NixOS VM tests. |

Start with `just verdict` while iterating. Broader build or tooling changes can select all crates. Logs are written under `.target/logs/`.

For a focused test, use `just test-crates -p PACKAGE -- TEST_NAME`. See [journeys](../testing/journey.md) for desktop tests and [VM testing](../testing/journey-nixos-vm.md) for login and lock coverage. A VM result marked `REDUCED` only proves that the greeter boots.

## Build profile

`just build-dev` makes a development build; `just build` builds release binaries. Outputs go under `.target/`.

Tests use the `flow` profile. Interactive development sessions and benchmarks use `bench-fast`; shipping builds use `release`. NixOS tests use `vmtest`, which does not validate the shipping release build.

## More commands

Use `just --list` for the full list and `just tool` for individual repository checks. `just bench` runs compositor benchmarks; [profiling](../architecture/profiler.md) helps investigate performance issues.

Command definitions live in the [Justfile](../../.justfile).
