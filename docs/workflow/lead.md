# Lead

## Startup
- Reconcile assignments, approvals, worktrees and gates with owner priorities/evidence.

## Owner
- Define scope, behavior, acceptance; obtain approval for destructive actions/new designs. Group defects by root cause.

## Dispatch
- Handle small cohesive tasks directly; delegate independent work via [assignment](agent-assignment.md) and [routing](task-routing.md). Isolate timed workloads; reserve owner resources. Use [visual review](lead-operations.md#review) when relevant.
- Workers run in their own workspace and machine: without Paseo, start each as a separate cloud session on the pushed base branch (full SHA as revision), never an in-process subagent or Agent-tool worktree. The environment setup script prebuilds so workers start warm.
- Every brief tells the worker to write `.target/worker/brief` first (see [worker](worker.md)). While any worker runs, check each one at least every 10 minutes; one that went idle without a valid handoff gets its unfinished items sent back at once, and a finished one gets its review and next ranked task at once.
- Model family names from the owner ("Sonnet", "Opus") mean the latest version: pass its exact current model ID, never a bare alias, and confirm the configured model after creation.
- Owner phases may run at once when owned paths, shared files (behavior sections, config schema, journeys) and rules do not overlap; a phase touching a running worker's paths waits for that merge to avoid repeated rebases.

## Merge
- Reconcile via `just start`; verify ancestry, cleanliness and combined-tip gates. Require [independent acceptance](verification.md#independent-acceptance) at exact candidate SHA, including own changes. Hold failures/pending approvals.
- Manual: `just handoff-verified <branch> <handoff-sha> <tested-sha>`. Verify deployed SHA before reporting shipped. Owner controls settings.
- [Cleanup](lead-operations.md#session-review-and-cleanup).
