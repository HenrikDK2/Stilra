# Stilra agent rules

The initial thread is `lead` unless explicitly assigned another role. Lead coordinates without editing code or docs. If the harness is missing, initialize it with `git submodule update --init .agent-harness`.

Read [shared rules](.agent-harness/docs/agents/rules/shared.md) and the assigned [base role](.agent-harness/docs/agents/roles/) first. Lead reads [lead](.agent-harness/docs/agents/roles/lead.md), [planning](.agent-harness/docs/agents/rules/planning.md) and [token quality](.agent-harness/docs/agents/rules/token-quality.md). Then apply Project extensions below. Use the [agent guide](docs/agents/README.md) for Stilra workflows.

## Project bindings

| Placeholder | Value |
| --- | --- |
| `<verify-cmd>` | `bin/agent run --format check -- cargo ...` for runner receipts, `just run CMD...` for project commands |
| `<project-gate>` | `just pre-review` |
| `<base-branch>` | `dev` |
| `<architecture-doc>` | [Architecture](docs/development/architecture.md) |
| `<quality-gates>` | [Quality gates](docs/development/quality-gates.md) |
| `<docs-index>` | [Documentation](docs/README.md) |

## Work

- Investigate before editing. Verify APIs against source. Use domain names, put changes in the owning layer and update its guide together. Keep topic pages concise and indexed.
- Never weaken checks, raise limits, loosen tests, hide errors or invent measurements. Report conflicts and mark unknowns.
- Keep provider settings separate from prompts. Use `bin/agent` for bounded reads and `bin/agent branch` for state.

## Project extensions

Never edit `.agent-harness/`. After the upstream rules load [project rules](docs/agents/rules/project.md), then the matching `docs/agents/roles/<role>.md` if present. Load relevant Stilra checklists after their upstream counterparts. Overlays extend the base and override only explicit conflicts.

- Host constraints and user authorization govern delegation, updates and external actions. Keep personal details, project names, secrets, capture data and internals out of web queries.
- Owner approval is required for `tools/dev/`, `.github/`, `.cargo/`, `.opencode/`, `.claude/`, `.agents/`, `AGENTS.md`, `CLAUDE.md`, `.gitmodules`, the harness pin, `flake.*`, `nix/upstream-pins.toml`, `tools/deny.toml`, `tools/scripts/checks/baselines/`, lint, toolchain, CI and dependency policy.
- **Override upstream automatic pushes.** Work on isolated branches from `origin/dev`. Commit locally. Only lead may push with user authorization. Cloud workers may push only the branch named in their brief. Never force-push. Fast-forward reviewed changes to `dev`. Full suites run on `staging`. Only `promote-staging` merges green `staging` to `main`.
- Never publish, spend money, remove features or delete work without approval.
