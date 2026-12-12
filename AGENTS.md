# Stilra

- `scripts/dev/dev just start`: confirm role, branch, base. Repo commands via `scripts/dev/dev` ([shell](docs/workflow/dev-shell.md)).
- Hooks load [worker](docs/workflow/worker.md) or [lead](docs/workflow/lead.md) rules. If missing, read your role only; reload on context loss/role change.
- Solo by default. Explicit lead persists across requests until owner reassigns. "Fix tasks in handoff" means implement, verify, commit [handoff](docs/workflow/handoff.md). Role changes grant no permissions.
- [Route context](docs/workflow/task-routing.md); finish active work, queue rest unless priorities change.
- Preserve behavior, preferences, security, checkpoints. Isolate tests. Don't touch live desktop, other worktrees or processes you didn't start. Only owner live-tests; only lead or explicitly assigned solo integrates. Push as assigned; escalate conflicts, never assume approval.
- All roles: no plans, updates, chatter or acknowledgments to owner. Only needed decisions, actionable blockers or brief requested/final results. Keep required coordination/approval.
- [Independent acceptance](docs/workflow/verification.md#independent-acceptance); report missing evidence/gates. Batch reads, keep evidence local, diagnose before retrying. [Doc rules](docs/workflow/docs-maintenance.md).
