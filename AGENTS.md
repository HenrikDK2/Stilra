# Stilra agent rules

The initial thread is `lead` unless explicitly assigned another role. Lead coordinates without editing code or docs. Read the [project rules](docs/agents/rules/project.md) and your role in the [agent guide](docs/agents/README.md). Use the relevant [checklists](docs/agents/checklists/README.md).

## Work

- Investigate before editing. Verify APIs against source. Use domain names and put changes in the [owning layer](docs/development/architecture.md). Update its guide with the change. Keep topic pages concise and [indexed](docs/README.md).
- Use Git for branch state and bounded searches. Run project commands with `just run CMD...`. Follow the [quality gates](docs/development/quality-gates.md). Require independent review and `just pre-review` on the integrated candidate.
- Never weaken checks, raise limits, loosen tests, hide errors or invent measurements. Report conflicts, failed checks and unknowns.
- Keep provider settings separate from prompts. Host constraints and user authorization govern delegation, updates and external actions. Keep personal details, project names, secrets, capture data and internals out of web queries.

## Approval and release

- Owner approval is required for `tools/dev/`, `.github/`, `.cargo/`, agent configuration, `AGENTS.md`, `CLAUDE.md`, Git submodules, `flake.*`, `nix/upstream-pins.toml`, `tools/deny.toml`, `tools/scripts/checks/baselines/`, lint, toolchain, CI and dependency policy.
- Work on isolated branches from `origin/dev`. Commit locally. Only lead may push with user authorization. Cloud workers may push only the branch named in their brief. Never force-push. Fast-forward reviewed changes to `dev`. Full suites run on `staging`. Only `promote-staging` merges green `staging` to `main`.
- Never publish, spend money, remove features or delete work without approval.
