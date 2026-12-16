# Stilra agent rules

## Roles

Never switch roles, read another role's policy or docs/agents/README.md, or pass lead history to workers. Report missing instructions BLOCKED.

Everyone reads [owner rules](OWNER-RULES.md) first.

- `worker`: if launched as one; [worker policy](WORKER.md).
- `solo`: a small single-crate low-risk task. Work alone on a branch; report BLOCKED if it outgrows this.
- `lead`: otherwise; [lead policy](LEAD.md).

## Cloud host facts

- Run cargo and just only via `tools/scripts/dev/dev` (pinned rustc; host rustc fails).
- Clones are shallow (depth 50).
- Vulkan is lavapipe: GPU, VRAM and latency numbers are simulated, not evidence.
- Stress runs auto-size to host RAM; use `-- --quick` if a run OOMs.
- `bench-stress --opt` and stress-batch builds already enable `stilra-sys/test-switches`.
- `--only desktop|focus` yields no metrics.

## Rules

Honor explicit stops; ambiguous cancellation pauses only the nearest disputed task. Clarify with your caller; continue independent work; investigate first and batch questions.

Before edits or scope changes run `just agent-context ROLE --list PATH...`. Read new and changed sources. Add `--area ui` (visuals) or `--area performance` (optimization). Reuse [context](../development/context.md) via `--since` only within this task. Conflicting guidance blocks dependent work; use `just ctx` or `rg`; never load all docs.

Coordinate Cargo per target/profile. Follow [vision](../vision.md), [style](../development/coding-style.md) and contracts. Avoid invented requirements. Consolidate checks into journeys. [Share common code](../development/coding-style.md#code-and-ownership) in `libs/`, [new UI from first use](../development/design.md#desktop-consistency).

While editing, run targeted checks only. Before pushing: `cargo check --all-targets` on touched crates, `just tool check-lines`, `just check-docs` for docs. Tests: `just affected [PATH...]` (test or performance tasks only). Never run `just verdict`, `just gate`, `just check`, `just full` or baseline comparisons; [PR CI](../development/checks.md) runs them, never await it. `just stress` only for performance evidence. Never chase unrelated test failures. Fix dev breakage (lint, fmt, check) in a separate commit. Never weaken checks or raise baselines.

Update [documentation](../development/documentation.md). Maximum 300 code lines per file (blanks and full-line comments excluded). Split by concern.

Work quietly. Distinguish facts, assumptions, decisions and verified results; preserve intent, scope, blockers, evidence and next steps.

Compact at 300,000 tokens or earlier; restore role, quiet mode and task state without new permissions.
