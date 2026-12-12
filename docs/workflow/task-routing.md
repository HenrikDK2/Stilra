# Task routing — lookup only

Hooks load role/task. Start with assigned contracts/gates; fetch more as needed. Prefix `scripts/dev/dev`. Never load raw [index](../context-index.json).

- `just tool task-context search 'query' --kind KIND --limit 8`: pointers (spec, policy, layout, journey, trace, reference).
- `just tool task-context show ID...`: full sections and required dependencies once; related if affected. `--write-manifest .target/context-1.json`; later `--known .target/context-1.json` only while exact text is retained. Omit after compaction/read loss.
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

UI: `design.core` lists required groups. If unsure, use all `design.principles`. Same scope for implementation/review.

## Context budget
Start ~800 code tokens (estimate) + full required contracts; expand to 2000+ as needed. Batch ranges, raw logs local. Avoid rereads; check stale routing against code/contracts. [Measurement](token-usage.md).
