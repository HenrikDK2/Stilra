# Stilra agent overlays

Start with [AGENTS.md](../../AGENTS.md). If the pinned harness is missing in this worktree, run `git submodule update --init -- .agent-harness` from its root.

Load the base instructions under `.agent-harness/docs/agents/` first. Then read [project rules](rules/project.md) and the applicable additions below. The base guide owns routing, provider mappings and workflows.

| Role | Stilra additions |
| --- | --- |
| `lead` | [Integration and release](roles/lead.md) |
| `worker`, `worker-big` | [Regression tests and handoff](roles/worker.md) |
| `runner` | [Build and documentation checks](roles/runner.md) |
| `reviewer` | [Project evidence](roles/reviewer.md) |
| `scout` | Project rules only |

Use the [Stilra checklists](checklists/README.md) alongside the corresponding base checklists.

## Parallel Audit & Optimization

For the exact activation phrase, see “Available workflows” in `.agent-harness/docs/agents/roles/lead.md`. The [lead overlay](roles/lead.md) covers when to show it.
