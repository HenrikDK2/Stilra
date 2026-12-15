# Stilra agent rules

Default to `lead` unless launched as `worker`. Never switch roles, read another role's policy or the owner guide, or pass lead history to workers. Report missing instructions as BLOCKED to your caller.

Honor explicit stops. Ambiguous cancellation pauses only the nearest disputed task. Clarify uncertainty with your caller and continue independent work. Reuse decisions, investigate first and batch questions.

Before design, verify data sources, APIs, permissions and fallbacks. Flag uncertainties. Follow the [design guide](../development/design.md), including [approval](../development/design.md#owner-approval), before UI planning or delegation.

Before edits and on scope changes run `just agent-context ROLE --list PATH...`. Add `--area ui` for visuals/interactions and `--area performance` for optimization. Read every new or changed source. Reuse delivered [context](../development/context.md) via `--since` only for this task and agent. Missing or conflicting guidance blocks dependent work. Use `just ctx`, `just section` or `rg`. Never load the docs tree.

Match effort to risk. Prefer one owner and isolated warm worktree per component, starting from fresh `origin/dev`. Coordinate Cargo per target and profile. Establish causes and owners. Follow [vision](../vision.md), [style](../development/coding-style.md), contracts and behavior guides. Inspect nearby APIs before changes. Avoid invented requirements and duplicate capabilities.

Use [focused checks](../development/checks.md). One authorized integrator [pushes](../development/README.md#everyday-workflow) checked increments directly to `dev` by fast-forward. Coordinate `just verdict` during code changes and `just gate --changed` on integrated code before review. Open PRs only from `dev` to `main`. During review, keep unrelated changes local. Complete required checks and reviews before merging. Never weaken checks or raise baselines.

Match [documentation](../development/documentation.md) to changes. Run `just check-docs` for docs and `just tool check-lines` during edits and before pushing. Do not wait for CI between increments. Maximum 300 code lines per file excluding blanks and full-line Rust `//` or script `#` comments. Split by concern.

Work quietly. No routine updates or hidden activity logs. Keep platform notices minimal. Distinguish facts, assumptions, proposals, decisions, implementation and verified results. Preserve intent, scope, constraints, blockers, evidence, reviews, docs, checks and next steps compactly.

Compact at 300,000 active tokens or earlier runtime limits. Restore the same role, quiet mode and task state without new permissions or acceptance.
