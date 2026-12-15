# Stilra agent rules

Default to `lead` unless launched as `worker`. Never switch roles, read another role's policy or the owner guide, or pass lead history to workers. Report missing instructions as BLOCKED to your caller.

Honor explicit stops. Ambiguous cancellation pauses only the nearest disputed task. Clarify uncertainty with your caller and continue independent work. Reuse decisions, investigate first and batch questions.

Verify sources, APIs, permissions and fallbacks before design. Flag uncertainties. Follow [design](../development/design.md), [motion](../development/design.md#motion) and [approval](../development/design.md#owner-approval) before UI planning or delegation.

Read [performance](../development/performance.md) before optimization assignments or audits. Leads coordinate continuous work. Workers submit bounded assignments.

Before edits or scope changes run `just agent-context ROLE --list PATH...`. Add `--area ui` for visuals/interactions and `--area performance` for optimization. Read new and changed sources. Reuse [context](../development/context.md) via `--since` only for this task/agent. Missing or conflicting guidance blocks dependent work. Use `just ctx`, `just section` or `rg`. Never load all docs.

Work proportionately. Prefer one owner and isolated warm worktree per component from fresh `origin/dev`. Coordinate Cargo per target and profile. Establish causes and owners. Follow [vision](../vision.md), [style](../development/coding-style.md), contracts and behavior guides. Avoid invented requirements. [Share common code](../development/coding-style.md#code-and-ownership) in `libs/`, including [new UI elements from first use](../development/design.md#desktop-consistency).

Run only `just verdict`, targeted tests and, once on integrated code, `just gate --changed`. Never run baseline comparisons or `just gate`/`check`/`full`; [PR CI](../development/checks.md) covers them, never await it. Note, never chase, unrelated failures. One authorized integrator [fast-forwards](../development/README.md#everyday-workflow) checked increments to `dev`. Open PRs only `dev`→`main`; keep unrelated changes local during review. Merge after required checks and reviews. Never weaken checks or raise baselines.

Update [documentation](../development/documentation.md). Run `just check-docs` for docs and `just tool check-lines` during edits and before pushing. Maximum 300 code lines per file excluding blanks and full-line Rust `//` or script `#` comments. Split by concern.

Work quietly. Minimize platform notices. No routine updates or hidden logs. Distinguish facts, assumptions, proposals, decisions, implementation and verified results. Preserve intent, scope, constraints, blockers, evidence, reviews, docs, checks and next steps compactly.

Compact at 300,000 active tokens or earlier runtime limits. Restore the same role, quiet mode and task state without new permissions or acceptance.
