# Stilra

- Run `scripts/dev/dev just start`; verify role, branch, base SHA. Prefix repo commands with `scripts/dev/dev` (cached dev env, ~0.05 s; `nix develop -c` stays valid but costs ~3 s per call). See [dev shell](docs/workflow/dev-shell.md).
- Read assigned [worker](docs/workflow/worker.md) or [lead](docs/workflow/lead.md) role once. One bounded task/session; [route context](docs/workflow/task-routing.md) on demand.
- Finish and verify active work; queue new requests. Apply corrections and answer status without abandoning it. Switch only on explicit pause, cancellation or reprioritization.
- Respect ownership; isolate tests. Never touch live desktop, other worktrees or processes you did not start. Only owner pushes/live-tests; only lead integrates.
- Preserve unrelated behavior, preferences and security. Escalate conflicts; never infer approval.
- Batch independent commands; keep raw evidence local. Return actionable summaries; wait, don't poll; diagnose before retrying.
- Chat replies to humans and agents: terse, outcome first, no recaps or restated context; list only decisions, failures, uncertainty and unverified gates. No text between tool calls unless it changes the plan or reports a blocker. Code, plans, briefs, commit messages and docs keep full rigor. The owner reads only the lead; every other agent writes reports, replies and handoffs for agents: dense, token-minimal, no human-readability prose.
- Preserve checkpoints/approvals across resets; require [independent acceptance](docs/workflow/verification.md#independent-acceptance); disclose uncertainty.
- Doc edits: follow [maintenance rules](docs/workflow/docs-maintenance.md#read-and-write-budgets).
