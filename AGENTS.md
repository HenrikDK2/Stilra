# Stilra

- `scripts/dev/dev just start`: confirm role/branch/base. Run repo commands via [dev shell](docs/workflow/dev-shell.md).
- Hooks load [worker](docs/workflow/worker.md) or [lead](docs/workflow/lead.md); if missing, read only your role. Reload on context loss/role change.
- Direct request = solo; explicit lead = lead. "Fix tasks in handoff": implement, verify, commit [handoff](docs/workflow/handoff.md). Role ≠ permission. [Route context](docs/workflow/task-routing.md); finish active work, queue rest unless reprioritized.
- Preserve behavior, preferences, security and checkpoints. Isolate tests; don't touch live desktop, other worktrees or processes you didn't start. Only owner live-tests; only lead or explicitly assigned solo integrates. Push as assigned; escalate conflicts, never assume approval.
- Silent work: no owner chatter, plans or updates; only decisions, blockers, requested/final results. Keep coordination/approvals.
- [Independent acceptance](docs/workflow/verification.md#independent-acceptance); disclose missing evidence/gates. Batch reads, evidence local, diagnose before retrying. [Doc rules](docs/workflow/docs-maintenance.md).
