# Stilra

- Run `nix develop -c just start`; verify role, branch, base SHA. Prefix repo commands with `nix develop -c`.
- Read assigned [worker](docs/workflow/worker.md) or [lead](docs/workflow/lead.md) role once. One bounded task/session; [route context](docs/workflow/task-routing.md) on demand.
- Finish and verify active work; queue new requests. Apply corrections and answer status without abandoning it. Switch only on explicit pause, cancellation or reprioritization.
- Respect ownership; isolate tests. Never touch live desktop, other worktrees or processes you did not start. Only owner pushes/live-tests; only lead integrates.
- Preserve unrelated behavior, preferences and security. Escalate conflicts; never infer approval.
- Batch independent commands; keep raw evidence local. Return actionable summaries; wait, don't poll; diagnose before retrying.
- Preserve checkpoints/approvals across resets; require [independent acceptance](docs/workflow/verification.md#independent-acceptance); disclose uncertainty.
- Doc edits: follow [maintenance rules](docs/workflow/docs-maintenance.md#read-and-write-budgets).
