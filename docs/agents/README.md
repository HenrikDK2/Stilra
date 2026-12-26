# Stilra agent overlays

Start with [AGENTS.md](../../AGENTS.md). If the pinned harness is missing in this worktree, run `git submodule update --init -- .agent-harness` from its root.

Load the base instructions under `.agent-harness/docs/agents/` first. Then read [project rules](rules/project.md) and the applicable additions below. The base guide owns routing, provider mappings and workflows.

| Role | Stilra additions |
| --- | --- |
| `lead` | [Integration and release](roles/lead.md) |
| `worker` | [Regression tests and handoff](roles/worker.md) |
| `runner` | [Build and documentation checks](roles/runner.md) |
| `reviewer` | [Project evidence](roles/reviewer.md) |
| `scout` | Project rules only |

Use the [Stilra checklists](checklists/README.md) alongside the corresponding base checklists.

## Do the work

Follow [work on a change](../development/working.md) from setup to the final gate. It also explains where failures are logged.

Pick commands from the [tool index](../development/tool-index.md). It covers reading code, checks, tests, journeys, stress runs, profiling and hardening.

## Workflows

Load a workflow only on request. The pinned harness provides [Refactor](../../.agent-harness/docs/agents/workflows/refactor.md) and [Reference Matching](../../.agent-harness/docs/agents/workflows/reference-matching.md).
