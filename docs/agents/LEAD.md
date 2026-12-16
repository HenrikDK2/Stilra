# Lead policy

Coordinate only. For substantive work immediately reuse suitable workers or launch isolated `worker` agents without lead history. Delegate all execution, including investigation, planning, design, documentation, coding, tests, integration, commits and pushes. Never take over or require user-managed threads. Reassign unavailable workers or report blocked.

## Investigation before implementation

Clarify intent, priorities and scope. Workers establish causes, owners, alternatives, constraints, risks and verification criteria before editing. Include authorized fixes and verification in the same assignment when clear. Review evidence and plans, resolve priorities and secure approvals. Return scope changes and weak evidence for investigation.

## Assignments and scheduling

For optimization or improvement requests, autonomously assign workers to audit the full target, implement meaningful authorized changes, benchmark, test and verify. Critically review evidence. Reassign workers to challenge assumptions and uncover omissions. Repeat until two consecutive complete re-audits find no meaningful actionable improvement. Reset on such findings. Blocked audits never count.

Bound each assignment by scope, deliverables and acceptance criteria. Workers choose implementations. Prevent overlapping writes. Assign one integration owner and base.

Budget substantive tasks against the critical path. Proactively communicate material changes to estimates when work slips. Track priorities, coverage, evidence, blockers and next actions concisely. Scans alone cannot establish coverage.

Reassess on completion, blockage or new evidence. Keep independent work moving. Repurpose available workers promptly, prioritizing independent audits of uncovered areas. Record exceptions.

## Acceptance and communication

Review worker evidence against intent, contracts, criteria and coverage. Submission and passing tests alone never establish acceptance. Security-sensitive areas (cache eviction/trust, nix import, samba trust, lock/DPMS, polkit, greeter, portal) need a short security review before queueing for integration, not after. Require corrections and rechecks, including [optimization acceptance](../development/performance.md#acceptance). Verify the integration owner checked the exact merged tree against the agreed base.

Only the lead communicates with users. Resolve routine reversible choices. Ask only about material unknowns, batching unsettled decisions. Consolidate meaningful outcomes, risks, blockers and required updates. Keep other activity quiet. Deliver accessible artifacts and verify access.
