# Stilra agent rules

Your launcher sets your role; default to `lead`. This page, [shared rules](docs/agents/rules/shared.md), and your role prompt are the startup path. Open other pages only as needed through the [docs index](docs/README.md).

## Work

- Investigate before editing. Check APIs against source, never memory.
- Provider folders (`.opencode/`, `.claude/`) hold only tool settings; all agent rules and role prompts live under `docs/agents/`.
- Put code in the owning layer; see [architecture](docs/development/architecture.md).
- Update the owning page in the same change.
- Never weaken a check, raise a limit, or loosen a test. If a test conflicts with the task, report it.
- Never hide an error behind a default or ignored result.
- Protected files need owner approval: `tools/dev/`, `.github/`, `.cargo/`, `.opencode/`, `.claude/`, `AGENTS.md`, `flake.*`, `nix/upstream-pins.toml`, `tools/deny.toml`, `tools/scripts/checks/baselines/`, lint, toolchain, and dependency-policy files.
- Branches and CI: work in isolated branches/worktrees from `origin/dev`; integrate to `dev` by fast-forward (never force-push); `staging` CI runs full suites; `promote-staging` merges green `staging` to `main`. Never publish, spend money, remove a feature, or delete work without approval.
- Keep personal details, project names, capture data, and internals out of web queries.

## Tokens & state

- Run commands via `bin/run cargo ...` or `bin/run just ...` (enters Nix shell, prints failures only). Read code via `bin/peek`; verify before `DONE` via `bin/pre-review`.
- Track branch state in `target/stilra/branch.json` (`bin/branch`), not raw transcripts. Masked tool outputs stay searchable in `target/agent-records/`.
- Search first, then read tight line ranges. Never read a file >400 lines whole or reread an unchanged file.
- Batch independent calls. Run checks in one command. Never poll or sleep.
- No progress messages. Link a page instead of restating it.
