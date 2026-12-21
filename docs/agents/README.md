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

## Do the work

Follow [work on a change](../development/working.md) from setup to the final gate. It also explains where failures are logged.

Pick commands from the [tool index](../development/tool-index.md). It covers reading code, checks, tests, journeys, stress runs, profiling and hardening.

## Workflows

The harness provides three audits in `.agent-harness/docs/agents/workflows/`. Start one only when the user asks for it.

| Workflow | File |
| --- | --- |
| Bugs & Performance | `bugs-and-perf.md` |
| Architecture Drift & Duplication | `architecture-drift.md` |
| Dev Loop Speed | `dev-speed.md` |
