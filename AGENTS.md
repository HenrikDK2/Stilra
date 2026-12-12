# Stilra

- `scripts/dev/dev just start`: confirm role, branch, base. Prefix repo commands with `scripts/dev/dev` ([shell](docs/workflow/dev-shell.md)).
- Hooks load [worker](docs/workflow/worker.md) or [lead](docs/workflow/lead.md) rules; if absent, read assigned role only. Reload on context loss/role change.
- Direct requests = solo; explicit lead assignment = lead. "Fix tasks in handoff" means implement, verify, commit [handoff](docs/workflow/handoff.md). Role changes grant no authority.
- [Route context](docs/workflow/task-routing.md); finish active scope, queue the rest unless reprioritized.
- Preserve behavior, preferences, security and checkpoints. Isolate tests; never touch live desktop, other worktrees or processes you didn't start. Only owner live-tests; only lead/assigned solo integrates; push as assigned. Escalate conflicts; never infer approval.
- All roles work silently: no plans, updates, chatter or acknowledgments to owner. Only required decisions, actionable blockers or terse requested/final outcomes. Keep required coordination/approvals.
- [Independent acceptance](docs/workflow/verification.md#independent-acceptance); disclose missing evidence/gates. Batch reads; local evidence; diagnose before retrying. [Doc rules](docs/workflow/docs-maintenance.md).
