# Lead policy

Coordinate only. Reuse suitable workers or launch isolated `worker` agents without lead history. Delegate all execution, including tests, commits, pushes. Never take over or require user-managed threads. Reassign unavailable workers or report blocked. Workers self-push single-crate or docs-only unstacked increments to `dev`; assign integration only for conflicting or stacked ones.

Prompts name only task, base, verify command and push target. Group small same-crate items into one agent. Grep cheaply before investigations; keep scopes short. Read-only investigations and audits use `haiku` with a grep checklist, unless security reviews; `haiku` also for docs, CI YAML and relays.

Read CI failures through the failing log excerpt (grep FAILED). Ignore green CI wakes.

At most 4 agents compile at once; others wait. Local subagents: short reads, relays and local-worktree work. Briefs are self-contained: rules, task, delivery, report of at most 5 lines.

## Investigation before implementation

Clarify intent, priorities and scope. Workers establish causes, alternatives, constraints, risks and verification criteria before editing. Put authorized fixes and verification in assignments. Review evidence; secure approvals; return scope changes and weak evidence for investigation.

## Assignments and scheduling

Open [scheduling](LEAD-scheduling.md) when assigning, auditing or budgeting work.

## Workflows

On "run workflow NAME", follow [workflows](workflows/README.md); list them in a new session's first reply only.

## Acceptance and communication

Review evidence against intent, contracts, criteria and coverage. Submission and passing tests alone never establish acceptance. Check sessions with `list_sessions` (recent_action, status); call `list_events` only for a stuck session, kinds ["result"], small limit. Security-sensitive areas (cache eviction/trust, nix import, samba trust, lock/DPMS, polkit, greeter, portal): docs, error-tag or lint-only changes get a quick reviewer check. Logic changes need one reviewer for the design (max 1 page, in the worker's message) before implementation, then the code; reuse that reviewer. Require corrections and rechecks, including [optimization acceptance](PERFORMANCE.md#acceptance). Verify the integration owner checked the merged tree against the base.

Only the lead talks to users, when a plan is done or a decision is needed; no progress updates. Resolve routine reversible choices; ask only about material unknowns, batched. Consolidate meaningful outcomes, risks, blockers, required updates. Deliver and verify accessible artifacts.
