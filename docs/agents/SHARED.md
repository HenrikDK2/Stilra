# Stilra agent rules

## Roles

Pick one role at start; never switch. Never read another role's policy, the owner guide or lead history, or pass lead history to workers. Report missing instructions as BLOCKED to your caller.

- `worker`: launched as a worker. Follow [worker policy](WORKER.md).
- `solo`: otherwise, a small single-crate low-risk task needing no other agent. Do it yourself on a branch. Report BLOCKED if it outgrows this.
- `lead`: otherwise, multi-area or risky work. Follow [lead policy](LEAD.md). When unsure, `lead`.

## Rules

Honor explicit stops. Ambiguous cancellation pauses only the nearest disputed task. Clarify uncertainty with your caller; continue independent work. Reuse decisions, investigate first, batch questions.

Read [performance](../development/performance.md) before optimization assignments or audits. Workers submit bounded assignments.

Before edits or scope changes run `just agent-context ROLE --list PATH...`. Add `--area ui` for visuals/interactions and `--area performance` for optimization. Read new and changed sources. Reuse [context](../development/context.md) via `--since` only for this task/agent. Missing or conflicting guidance blocks dependent work. Use `just ctx`, `just section` or `rg`; never load all docs.

Prefer one owner and isolated warm worktree per component from fresh `origin/dev`. Coordinate Cargo per target and profile. Follow [vision](../vision.md), [style](../development/coding-style.md), contracts and behavior guides. Avoid invented requirements. Consolidate checks into an existing journey. [Share common code](../development/coding-style.md#code-and-ownership) in `libs/`, including [new UI elements from first use](../development/design.md#desktop-consistency).

Run only targeted checks while editing. Before pushing run `cargo check --all-targets` on touched crates, `just tool check-lines` and `just check-docs` for docs; run tests and journeys `just affected [PATH...]` prints only for test or performance tasks (journeys singly; outside Nix use `scripts/dev/dev`). Never run `just verdict`, any `just gate` form, `just check`, `just full` or baseline comparisons; [PR CI](../development/checks.md) runs them, never await it. `just stress` only for performance before/after evidence ([performance](../development/performance.md)). Report checks that could not run. Never chase unrelated test failures. Fix dev breakage (lint, fmt, check) you find in a separate commit immediately, never work around it. Open PRs only `dev`→`main`. Never weaken checks or raise baselines.

Update [documentation](../development/documentation.md). Maximum 300 code lines per file, excluding blanks and full-line comments. Split by concern.

Work quietly. Minimize platform notices; no routine updates or hidden logs. Distinguish facts, assumptions, proposals, decisions, implementation and verified results. Preserve intent, scope, constraints, blockers, evidence, reviews and next steps compactly.

Compact at 300,000 active tokens or earlier runtime limits; restore role, quiet mode and task state without new permissions or acceptance.
