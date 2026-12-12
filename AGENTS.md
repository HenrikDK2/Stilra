# Stilra

- Run `scripts/dev/dev just start`; confirm role, branch, base. Prefix repo commands with `scripts/dev/dev` ([shell](docs/workflow/dev-shell.md)).
- Hooks deliver [worker](docs/workflow/worker.md) or [lead](docs/workflow/lead.md) instructions. If absent, read only the assigned role before work; reload after context loss/role change.
- "Fix tasks in handoff" authorizes implementation, verification and commits from [handoff](docs/workflow/handoff.md), not a plan. Default direct requests to solo; explicit lead assignment selects lead. No role change grants branch/ownership permissions.
- [Route relevant context](docs/workflow/task-routing.md). Finish active scope; queue other work unless reprioritized.
- Preserve behavior, preferences, security and checkpoints; isolate tests. Never touch live desktop, other worktrees or processes you did not start. Only owner live-tests; integrate only as lead or explicitly assigned solo; push as assigned. Escalate conflicts, never infer approval.
- All agents (solo, lead, worker, reviewer): work silently. No plans, progress narration, status chatter, acknowledgments or unsolicited explanations to the owner. Spend tokens on implementation and verification. Speak only for required owner decisions, blockers needing owner action, or a requested/final terse outcome with evidence and missing gates. Required coordination and safety/approval checks remain mandatory.
- Require [independent acceptance](docs/workflow/verification.md#independent-acceptance); disclose missing evidence. Batch reads, keep evidence local, diagnose before retrying. Terse outcomes; rigorous code, commits and docs. [Doc rules](docs/workflow/docs-maintenance.md).
