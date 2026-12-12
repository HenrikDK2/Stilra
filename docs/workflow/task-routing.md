# Task routing — lookup only

Hooks deliver role and active task. Start with assigned contracts/gates; fetch more only as needed. Use `scripts/dev/dev` prefix. Never load raw [index](../context-index.json).

- `just tool task-context search 'query' --kind KIND --limit 8`: pointers (spec, policy, layout, journey, trace, reference).
- `just tool task-context show ID...`: full canonical sections + required closure once; related optional. `--write-manifest .target/context-1.json`; later `--known .target/context-1.json` only while exact bodies remain in context. Omit after compact/read loss.
- `scripts/dev/ctx find TERMS`, `ctx pack TASK --budget 800` (estimated tokens), `ctx impact NAME`, `ctx show NAME`: source/callers/crates/tests. Expand as needed. `just layout WORD`: coarse ownership; discover source via ctx/Git, not inventories.
- `just tool task-context gates defect rendering`: extra gate policy; retain assigned gates/authority.

| Task | Start with | Expand if affected |
| --- | --- | --- |
| Behavior | matching spec ID | journey, related contracts |
| Bug/security | coding.issue-review, affected spec | trace, journeys |
| Config | config.sources, coding.preferences | Nix, restart |
| UI | design.core + affected groups, spec | app.widgets, design.evidence |
| New module | architecture.ownership | coding.style, ctx |
| Performance | performance.workflow, affected spec | performance.*, backend.renderer, trace |
| Hardware/guest | [Hardware](../testing/hardware-test.md) | owner-only live |
| Docs | [Maintenance](docs-maintenance.md) | affected canonical sections |

UI: `design.core` defines which additional groups are required. If unsure, use full `design.principles`. Same scope for implementation/review.

## Context budget
Start ~800 estimated code tokens + full required contracts; expand to 2000+ if needed. Batch ranges, keep raw logs local. Avoid rereads; resolve stale routing against code/contracts. [Measurement](token-usage.md).
