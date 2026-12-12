# Task routing — lookup only

Role rules arrive from hooks; start with assigned contract IDs/gates. For direct handoff work, use the injected active task and fetch further sections only as needed. Prefix commands with `scripts/dev/dev`. Never load the raw [index](../context-index.json).

- `just tool task-context search 'query' --kind KIND --limit 8`: pointers, not bodies (spec, policy, layout, journey, trace, reference).
- `just tool task-context show ID...`: complete canonical sections and required closure, each once; related IDs are optional. Use `--write-manifest .target/context-1.json`; later `--known .target/context-1.json` only while those exact bodies remain in context. After compaction/read loss, omit --known.
- `scripts/dev/ctx find TERMS`, `ctx pack TASK --budget 800` (estimated tokens), `ctx impact NAME`, `ctx show NAME`: source, callers, crates and tests. Expand budget only when needed. `just layout WORD` is a coarse ownership map; source discovery uses ctx or Git, not static file inventories.
- `just tool task-context gates defect rendering`: extra gate policy; retain exact assigned gates and authority.

| Task | Start with | Expand if affected |
| --- | --- | --- |
| Behavior | matching spec ID | journey, related contracts |
| Bug/security | coding.issue-review, affected spec | trace, journeys |
| Config | config.sources, coding.preferences | Nix, restart |
| UI | design.principles, affected spec | app.widgets, design.evidence |
| New module | architecture.ownership | coding.style, ctx |
| Performance | performance.workflow, affected spec | performance.*, backend.renderer, trace |
| Hardware/guest | [Hardware](../testing/hardware-test.md) | owner-only live |
| Docs | [Maintenance](docs-maintenance.md) | affected canonical sections |

## Context budget
Start with ~800 estimated tokens of code plus required contract bodies (never truncate); expand to 2000 or more for complex tasks. Read ranges and batch independent lookups. Keep raw logs local. Avoid repeated retained sections; resolve stale routing against code/contracts. [Measurement](token-usage.md).
