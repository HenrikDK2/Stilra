# Work on a change

Set up, change, test and gate. Other commands: [tool index](tool-index.md).

## 1. Set up

```sh
git submodule update --init -- .agent-harness
tools/scripts/dev/dev just doctor
```

`bin/run CMD` enters the dev shell and prints a summary; `tools/scripts/dev/dev CMD` shows full output. Cargo outside the root workspace (such as `tools/devtools`) needs `tools/scripts/dev/dev sh -c 'cargo ...'`.

## 2. Find the owner

1. Look up the component in the [source map](../reference/source-map.md).
2. Search with `bin/agent find` and `tools/devtools/dev-env peek symbol NAME`.
3. Check the layer rules in [architecture](architecture.md#contracts).

[AGENTS.md](../../AGENTS.md) lists paths that need owner approval.

## 3. Change and test

1. Before a bug fix, write a test that fails.
2. Run `bin/run just test-crates -p CRATE -- TEST_NAME`.
3. Update the guide that owns the behavior (`check-docs-sync` requires it for code changes).
4. For a new dependency, change `Cargo.toml` and `Cargo.lock`, then the lock's hash in `nix/lib/audited-hashes.nix`.
5. For performance, measure before and after ([methods](measuring.md)) and build nothing else meanwhile.

## 4. Run the gate

1. Run `bin/run just lint`. It formats and checks every repository rule, so the gate doesn't fail on it later.
2. Commit.
3. Run `bin/pre-review` in the background. Allow 15 minutes on four cores.
4. Read every result: each stage finishes even if another fails.

## 5. Read a failure

Gate logs are in `.target/logs/`: `gate-summary.log` (failed stages), `gate-lint.log` (rules and fixes), `test-crates.log` (tests and output), `gate-journey.log` (journeys). A timed-out journey leaves `.target/journey-shots/CASE/timeout.png`. `bin/run` and `bin/kit` log to `target/run-logs/` and `target/kit/`.

Rerun the test alone, then on the base commit. Call it an existing failure only if it fails there too. Never skip or loosen it. A cloud clone is shallow: run `git fetch --unshallow` before searching history.

## Cloud machine limits

There is no GPU, display or KVM, so label GPU, pacing and latency results as simulated (Lavapipe). `just vm-test` and [hardware checks](hardware-checks.md) cannot run.
