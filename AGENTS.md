# Stilra

- `scripts/dev/dev just start`: confirm role, branch, base. Repo commands via `scripts/dev/dev` ([shell](docs/workflow/dev-shell.md)).
- Hooks load [worker](docs/workflow/worker.md) or [lead](docs/workflow/lead.md) rules. If missing, read your role only; reload on context loss/role change.
- Solo by default. [Lead delegation](docs/workflow/lead.md#delegation-check) persists across requests and resumes until the owner reassigns. "Fix tasks in handoff" requires the worker or solo to implement, verify and commit [handoff](docs/workflow/handoff.md). Role changes grant no permissions.
- [Route context](docs/workflow/task-routing.md).
- [Optimization goal](.codex/optimization/GOAL.md)
- Preserve behavior, preferences, security, checkpoints. Isolate tests. Don't touch live desktop, other worktrees or processes you didn't start. Only owner live-tests. Only lead or explicitly assigned solo integrates to `main` unless owner redirects. [Optimization workers](.codex/optimization/GOAL.md#coordinate) publish assigned branches for lead acceptance. Escalate conflicts.
- Report results to lead. Lead shows owner design previews promptly. Keep updates brief.
- [Independent acceptance](docs/workflow/verification.md#independent-acceptance); report missing evidence/gates. Batch reads, keep evidence local, diagnose before retrying. [Doc rules](docs/workflow/docs-maintenance.md).
