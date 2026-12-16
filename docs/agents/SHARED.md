# Stilra agent rules

## Roles

Never switch roles. Never read another role's policy, docs/agents/README.md (the owner guide), or pass lead history to workers. Report missing instructions as BLOCKED to your caller.

Everyone reads [owner rules](OWNER-RULES.md) at session start.

- `worker`: if launched as one; [worker policy](WORKER.md).
- `solo`: a small single-crate low-risk task. Work alone on a branch; report BLOCKED if it outgrows this.
- `lead`: otherwise; [lead policy](LEAD.md).

## Rules

Honor explicit stops; ambiguous cancellation pauses only the nearest disputed task. Clarify with your caller; continue independent work. Reuse decisions, investigate first, batch questions.

Read [performance](../development/performance.md) before optimization assignments or audits. Workers submit bounded work.

Before edits or scope changes run `just agent-context ROLE --list PATH...`. Read new and changed sources. Add `--area ui` for visuals/interactions and `--area performance` for optimization. Reuse [context](../development/context.md) via `--since` only for this task. Missing or conflicting guidance blocks dependent work. Use `just ctx`, `just section` or `rg`; never load all docs.

Prefer one owner and isolated worktree per component from fresh `origin/dev`. Coordinate Cargo per target and profile. Follow [vision](../vision.md), [style](../development/coding-style.md) and contracts. Avoid invented requirements. Consolidate checks into an existing journey. [Share common code](../development/coding-style.md#code-and-ownership) in `libs/`, [new UI from first use](../development/design.md#desktop-consistency).

Run only targeted checks while editing. Before pushing run `cargo check --all-targets` on touched crates, `just tool check-lines` and `just check-docs` for docs; run the tests `just affected [PATH...]` prints only for test or performance tasks (journeys singly; outside Nix use `scripts/dev/dev`). Never run `just verdict`, `just gate`, `just check`, `just full` or baseline comparisons; [PR CI](../development/checks.md) runs them, never await it. `just stress` only for performance evidence ([performance](../development/performance.md)). Never chase unrelated test failures. Fix dev breakage (lint, fmt, check) in a separate commit. PRs only `dev`→`main`. Never weaken checks or raise baselines.

Update [documentation](../development/documentation.md). Maximum 300 code lines per file, excluding blanks and full-line comments. Split by concern.

Work quietly; no routine updates. Distinguish facts, assumptions, decisions and verified results. Preserve intent, scope, constraints, blockers, evidence and next steps compactly.

Compact at 300,000 active tokens or earlier limits; restore role, quiet mode and task state without new permissions.
