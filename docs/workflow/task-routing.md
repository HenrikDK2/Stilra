# Task routing — lookup only

Start with assigned contracts/gates; pass pointers, not copies. Never load the whole [index](../context-index.json). Prefix commands with `scripts/dev/dev`.

- `python3 scripts/checks/task-context.py show ID...`: canonical sections plus required dependencies, once each; `related` IDs are optional pointers, not evidence.
- `... search 'query' --kind KIND` (`spec`, `policy`, `layout`, `journey`, `trace`, `reference`): pointers only.
- `... gates defect rendering`: extra policy per change type; assigned gates still apply.
- `... list [--kind KIND]`; also `just section PATH|NAME HEADING`, `just layout`, `just journey-list`, `just read`. Verify source paths; hook refusals name the allowed command.

| Task | Start with | Expand if affected |
| --- | --- | --- |
| Behavior | matching `spec` ID | journey rows, related contracts |
| Bug/security | `coding.issue-review`, affected spec | trace, journeys |
| Config | `config.sources`, `coding.preferences` | Nix, restart behavior |
| Visual/widget | `design.principles`, affected spec | `app.widgets`, approval/evidence |
| New module | `architecture.ownership`, layout search | `coding.style` |
| Performance | `performance.workflow`, affected spec | `performance.*`, `backend.renderer`, trace |
| Hardware/guest | [Hardware](../testing/hardware-test.md) / VM | owner-only live |
| Docs | [Maintenance](docs-maintenance.md) | affected canonical sections |

Resolve stale routing against canonical docs and source; never omit required invariants.

## Context budget
- Mandatory instructions per role are capped by `scripts/checks/context-budget.py` (lint). Expand for correctness, not speculation.
- Read relevant ranges, not whole files; never truncate invariants or schemas. Keep raw logs local; return bounded errors, metrics and evidence paths. Levers and measurement: [token usage](token-usage.md).
