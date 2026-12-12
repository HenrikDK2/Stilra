# Stilra

- Run `scripts/dev/dev just start`; confirm role, branch and base. Prefix repo commands with `scripts/dev/dev` ([shell](docs/workflow/dev-shell.md)).
- Read role startup ([worker](docs/workflow/worker.md#rules), [lead](docs/workflow/lead.md#startup)); load other sections via [task routing](docs/workflow/task-routing.md) only when applicable.
- One active scoped task; finish/verify it, queue new work unless explicitly reprioritized. Respect ownership; isolate tests. Never touch live desktop, other worktrees or processes you did not start. Only owner live-tests; push/merge within assigned role.
- Preserve behavior, preferences and security. Escalate conflicts; never infer approval. Preserve checkpoints across resets. Require [independent acceptance](docs/workflow/verification.md#independent-acceptance); disclose missing evidence.
- Batch reads; keep raw evidence local; diagnose before retrying. Report only outcomes, decisions, failures and uncertainty; full rigor in code, commits and docs. [Doc rules](docs/workflow/docs-maintenance.md#read-and-write-budgets).
