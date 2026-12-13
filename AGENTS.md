# Stilra

- Run `scripts/dev/dev just start` (role, branch, base). [Commands](docs/workflow/dev-shell.md) via `scripts/dev/dev`.
- Hooks load [worker](docs/workflow/worker.md) or [lead](docs/workflow/lead.md). Read if missing or role/context changes.
- Solo. [Delegation](docs/workflow/lead.md#delegation-check) persists until owner reassignment. "Fix tasks in handoff": worker/solo implement, verify, commit [handoff](docs/workflow/handoff.md). No role-based grants.
- [Routing](docs/workflow/task-routing.md). [Optimization](.codex/optimization/GOAL.md).
- Preserve behavior, preferences, security, checkpoints. Isolate tests. Owner alone live-tests. Leave desktop, other worktrees and others' processes alone. Only lead or explicitly assigned solo integrates main unless owner redirects. Optimization workers push assigned branches for lead review. Escalate conflicts.
- Brief reports to lead, who promptly shares previews.
- [Independent acceptance](docs/workflow/verification.md#independent-acceptance): report missing evidence/gates. Batch reads, local evidence, diagnose retries. [Docs](docs/workflow/docs-maintenance.md).
