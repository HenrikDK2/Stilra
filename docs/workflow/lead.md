# Lead

## Startup
- Reconcile assignments, approvals, worktrees and gates with owner priorities/evidence.

## Owner
- Define scope, behavior, acceptance; obtain approval for destructive actions/new designs. Group defects by root cause.

## Dispatch
- Handle small cohesive tasks directly; delegate independent work via [assignment](agent-assignment.md) and [routing](task-routing.md). Isolate timed workloads; reserve owner resources. Use [visual review](lead-operations.md#review) when relevant.

## Merge
- Reconcile via `just start`; verify ancestry, cleanliness and combined-tip gates. Require [independent acceptance](verification.md#independent-acceptance) at exact candidate SHA, including own changes. Hold failures/pending approvals.
- Manual: `just handoff-verified <branch> <handoff-sha> <tested-sha>`. Verify deployed SHA before reporting shipped. Owner controls settings.
- [Cleanup](lead-operations.md#session-review-and-cleanup).
