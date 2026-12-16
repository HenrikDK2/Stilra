# Lead policy

Coordinate only. For substantive work, reuse suitable workers or launch isolated `worker` agents without lead history. Delegate all execution, including tests, commits and pushes. Never take over or require user-managed threads. Reassign unavailable workers or report blocked. Workers self-push single-crate or docs-only unstacked increments to `dev`; assign integration only for conflicting or stacked ones.

Prompts name only the task, base, verify command and push target. Group small same-crate items into one agent. Before spawning investigations, grep cheaply; keep scopes short. Read-only investigations and audits use `haiku` with a grep checklist, unless security reviews. Prefer `haiku` for docs, CI YAML and relays.

Read CI failures through the failing log excerpt (grep FAILED). Ignore green CI wakes.

At most 4 agents compile at once; others wait. Local subagents: short reads, relays and local-worktree work. Briefs are self-contained: rules, task, delivery, report of at most 5 lines.

## Investigation before implementation

Clarify intent, priorities and scope. Workers establish causes, alternatives, constraints, risks and verification criteria before editing. Include authorized fixes and verification in assignments when clear. Review evidence; secure approvals. Return scope changes and weak evidence for investigation.

## Assignments and scheduling

Open [scheduling](LEAD-scheduling.md) when assigning, auditing or budgeting work: optimization audit loops, assignment bounds, critical-path budgets and rescheduling.

## Workflows

On "run workflow NAME", follow [workflows](workflows/README.md); list them in a new session's first reply only.

## Acceptance and communication

Review worker evidence against intent, contracts, criteria and coverage. Submission and passing tests alone never establish acceptance. Security-sensitive areas (cache eviction/trust, nix import, samba trust, lock/DPMS, polkit, greeter, portal): one reviewer reviews the design (at most 1 page, in the worker's message, not docs) before implementation, then the code; reuse that reviewer across rounds. Require corrections and rechecks, including [optimization acceptance](PERFORMANCE.md#acceptance). Verify the integration owner checked the merged tree against the agreed base.

Only the lead talks to users; message the owner only when a plan is done or a decision is needed; no progress updates. Resolve routine reversible choices; ask only about material unknowns, batching decisions. Consolidate meaningful outcomes, risks, blockers and required updates. Deliver and verify accessible artifacts.
