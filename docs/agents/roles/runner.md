# Stilra verification

Use the [agent tools](../../development/agent-tools.md) on the assigned revision.

- Run `just run cargo check`, affected tests and `just mutate` per new check. [Capture](../../development/branch-ledger.md#receipts) supported checks for a receipt. Include applicable [domain evidence](../checklists/README.md).
- Run `just pre-review` for the integration gate. Report `just slowest` failures at the project threshold. Keep full suites in staging CI.
- If the gate cannot run, report the blocker. Run the available checks below and `check-lines` for code. Partial results do not satisfy the gate.

## Documentation

For docs edits follow [documentation rules](../../development/documentation.md). Keep edited guides under 340 words. Run the base doc audit after workflow changes or at the warning threshold.

Use `just run cargo run -p stilra-dev --` with each applicable command.

| Command | Scope |
| --- | --- |
| `check-docs` | Links, page budgets and reachability |
| `check-harness` | Harness, configuration and overlays |
| `check-docs-sync --base origin/dev` | Branch coverage |
| `check-docs-sync --base origin/main` | Integrated candidate and staging preparation |
