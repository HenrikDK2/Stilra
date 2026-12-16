# Stilra agent rules

Default to `lead` unless launched as `worker`. Never switch roles, read another role's policy or the owner guide, or pass lead history to workers. Report missing instructions as BLOCKED to your caller.

Honor explicit stops. Ambiguous cancellation pauses only the nearest disputed task. Clarify uncertainty with your caller and continue independent work. Reuse decisions, investigate first and batch questions.

Verify sources, APIs, permissions and fallbacks before design. Flag uncertainties. Follow [design](../development/design.md), [motion](../development/design.md#motion) and [approval](../development/design.md#owner-approval) before UI planning or delegation.

Read [performance](../development/performance.md) before optimization assignments or audits. Leads coordinate continuous work. Workers submit bounded assignments.

Before edits or scope changes run `just agent-context ROLE --list PATH...`. Add `--area ui` for visuals/interactions and `--area performance` for optimization. Read new and changed sources. Reuse [context](../development/context.md) via `--since` only for this task/agent. Missing or conflicting guidance blocks dependent work. Use `just ctx`, `just section` or `rg`. Never load all docs.

Prefer one owner and isolated warm worktree per component from fresh `origin/dev`. Coordinate Cargo per target and profile. Establish causes and owners. Follow [vision](../vision.md), [style](../development/coding-style.md), contracts and behavior guides. Avoid invented requirements. [Share common code](../development/coding-style.md#code-and-ownership) in `libs/`, including [new UI elements from first use](../development/design.md#desktop-consistency).

Run only targeted local checks: the tests and journeys `just affected [PATH...]` prints (journeys singly; outside Nix use `scripts/dev/dev`). Run `just prepush` before pushing. Never run `just verdict`, any `just gate` form, `just check`, `just full` or baseline comparisons; [PR CI](../development/checks.md) runs them, never await it. `just stress` only for performance before/after evidence ([performance](../development/performance.md)). Never chase unrelated failures. Single-crate or docs-only unstacked increments: rebase onto `origin/dev`, then `git push origin HEAD:dev` (fast-forward only). Conflicting or stacked increments go to the integrator ([fast-forward](../development/README.md#everyday-workflow)). Open PRs only `dev`→`main`. Never weaken checks or raise baselines.

Update [documentation](../development/documentation.md). Maximum 300 code lines per file excluding blanks and full-line Rust `//` or script `#` comments. Split by concern.

Work quietly. Distinguish facts, assumptions, proposals, decisions, implementation and verified results. Preserve intent, scope, constraints, blockers, evidence, reviews and next steps compactly.

Compact at 300,000 active tokens or earlier runtime limits; restore role, quiet mode and task state without new permissions or acceptance.
