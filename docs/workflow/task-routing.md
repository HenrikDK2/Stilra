# Task routing — lookup only

Start with assigned contracts/gates. Lead resolves IDs and required dependencies; pass pointers or exact retained sections, not redundant copies. Batch missing-ID lookups; never load the whole [index](../context-index.json). Commands omit required `scripts/dev/dev` (or `nix develop -c`) prefix.

- `python3 scripts/checks/task-context.py show ID...`: canonical sections + required dependencies, once each. `related` entries are optional expansion pointers, not evidence. Read any additional invariants affected by the actual change.
- `python3 scripts/checks/task-context.py search 'query' --kind spec`: pointers only; kinds `spec`, `policy`, `layout`, `journey`, `trace`, `reference`. Search layout/journey for matching entries, not whole files. Trace matches point to complete schemas and shared evidence rules.
- `python3 scripts/checks/task-context.py gates defect rendering`: additional policy for explicit change types; keep assigned gates.
- `python3 scripts/checks/task-context.py list`: IDs/headings; filter with `--kind`. Existing `context-lookup.py`, `just layout`, `just journey-list`, `just section`, `just read` remain supported. Use these for missing or unindexed context and verify source paths. `just section` takes a path or a docs name (`behavior`); `just last-report FILE` prints a worker report from saved `list_events` JSON. Hook refusals name the allowed command; `just test-hooks` covers them.

| Task | Start with | Expand if affected |
| --- | --- | --- |
| Behavior | [Behavior](../behavior/behavior.md) / matching `spec` ID | Journey rows, related contracts |
| Bug/security | `coding.issue-review`, affected spec | Trace, journeys |
| Config | `config.sources`, `coding.preferences` | Nix, restart behavior |
| Visual/widget | `design.principles`, affected spec | `app.widgets`, approval/evidence |
| New module | `architecture.ownership`, layout search | `coding.style` |
| Performance | `performance.workflow`, affected spec | `performance.architecture`, `performance.rendering`, `performance.resources`, `backend.renderer` (software/lavapipe), profiling/trace as needed |
| Hardware/guest | [Hardware](../testing/hardware-test.md) / VM | Shared verification; owner-only live |
| Integration/handoff | Assigned role | Assignment, matching evidence |
| Docs | [Maintenance](docs-maintenance.md) | Affected canonical sections, docs gates |

Optional: `show ID... --write-manifest <new-private-file>` records section hashes. Use `--known <manifest>` only when that exact context is still retained; never after context loss.

Resolve stale/incomplete routing against canonical docs and source; never omit required invariants.

## Context budget
- Soft initial budgets: ~1,000 instruction tokens (global/role/assignment); ~5,000 total with contracts/source. Expand for correctness, not speculation.
- Search symbols/callers/tests; read relevant ranges and necessary dependencies/failure paths. Never truncate invariants or schemas.
- Reuse retained context; after compaction restore checkpoint and missing text. Keep raw logs/traces local; return bounded errors, metrics, evidence paths.
- Measure input/output tokens, tool output, repeated reads, retries and acceptance per completed task when telemetry permits; label estimates.
