# Work on a change

Set up, change, test and gate. Other commands: [tool index](tool-index.md).

## 1. Set up

```sh
git submodule update --init -- .agent-harness
tools/scripts/dev/dev just doctor
```

| Form | Use it for |
| --- | --- |
| `bin/run CMD` | Everyday commands: enters the dev shell, prints a summary, logs the rest |
| `tools/scripts/dev/dev CMD` | Full output in the same shell |
| `tools/scripts/dev/dev sh -c 'cargo ...'` | Cargo outside the root workspace, such as `tools/devtools` |

## 2. Find the owner

1. Look up the component in the [source map](../reference/source-map.md).
2. Search for existing code with `bin/agent find` and `tools/devtools/dev-env peek symbol NAME`.
3. Check the layer rules in [architecture](architecture.md#contracts).

[AGENTS.md](../../AGENTS.md) lists paths that need owner approval.

## 3. Change and test

1. Before a bug fix, write a test that fails.
2. Run `bin/run just test-crates -p CRATE -- TEST_NAME`.
3. Update the guide that owns the behavior. `check-docs-sync` requires it for code changes.
4. For a new dependency, change `Cargo.toml` and `Cargo.lock`, then the lock's hash in `nix/lib/audited-hashes.nix`.
5. For performance, measure before and after ([methods](measuring.md)). Build nothing else meanwhile.

## 4. Run the gate

1. Run `bin/run just lint`: it formats and checks every repository rule, saving a failed gate.
2. Commit.
3. Run `bin/pre-review` in the background. Allow 15 minutes on four cores.
4. Read every result: each stage finishes even if another fails.

## 5. Read a failure

| Look at | For |
| --- | --- |
| `.target/logs/gate-summary.log` | Failed stages |
| `.target/logs/gate-lint.log` | Failed rules and their fixes |
| `.target/logs/test-crates.log` | Failed tests and output |
| `.target/logs/gate-journey.log` | Failed session journeys |
| `.target/journey-shots/CASE/timeout.png` | Last frame of a timed-out journey |
| `target/run-logs/`, `target/kit/` | Full output of `bin/run` and `bin/kit` tools |

`.target/` holds builds and gate logs. `target/` holds agent tools and their logs.

Rerun the test alone, then on the base commit. Call it an existing failure only if it fails there too. Never skip or loosen it. A cloud clone is shallow: run `git fetch --unshallow` before searching history.

## Limits of a cloud machine

There is no GPU, display or KVM. Lavapipe renders in software, so label GPU, pacing and latency results as simulated. `just vm-test` and [hardware checks](hardware-checks.md) cannot run.
