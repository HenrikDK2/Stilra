# Branch ledger

Record what a branch claims, who reviewed it and which checks passed. The ledger belongs to the [agent harness](agent-harness.md).

## Contract and reviews

Run `bin/agent branch init "claim" "verify command"` once per branch. Pass signatures, three failure modes and affected siblings to `bin/agent branch contract`. Quote literal arguments. Updating the contract preserves review rounds.

`bin/agent branch round --sha SHA AGENT VERDICT "summary"` records a checkpoint or review. Clearing a rejection on acceptance needs `--clears` with the original open rejection SHA. Check `bin/agent branch status`, `bin/agent branch --branch NAME status` or `bin/agent branch list` before continuing.

## Receipts

To prove a result, capture the check on the branch's own checkout and commit. Pass the printed ID and the same inner command, which must be the branch's verify command:

```sh
bin/agent run --format check --force -- cargo clippy -p stilra-lock
bin/agent branch round --sha "$(git rev-parse HEAD)" --receipt ID runner PASS 'cargo clippy -p stilra-lock'
bin/agent log read ID 1-40
```

`--format cargo-test` takes `cargo test`. Builds, checks, Clippy and `cargo nextest run` use `check`. Other commands, such as `just` recipes and `just pre-review`, run without a receipt. A run that skips or ignores a test gives none.

## Files and telemetry

The main worktree holds one ledger per branch under `target/agent/branches/`. `bin/agent branch metrics` summarizes shared harness telemetry in `target/agent-metrics/`. Run `python3 tools/devtools/tests/branch.py` for isolated worktree and quoting tests.
