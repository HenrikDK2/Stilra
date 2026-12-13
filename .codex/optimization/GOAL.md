# Continuous Stilra optimization

Improve CPU usage, retained RAM and Vulkan rendering on `origin/main`, preserving behavior, preferences, exact visuals, security, protocol correctness, responsiveness and frame pacing.

Use the available Goal/Persistent mode in the Stilra cloud chat. This document defines the workflow; it does not activate that mode or guarantee recovery after a cloud task terminates. No local computer or external controller is required by this workflow.

## Start or resume

Read `AGENTS.md`, the applicable role, [handoff](../../docs/workflow/handoff.md), [performance workflow](../../docs/performance/performance.md#workflow) and [CHECKPOINT.md](CHECKPOINT.md). Reconcile current branch heads and existing assignments before acting.

Preserve user changes. Reuse repository tooling, caches, state, orchestration, handoff and merge mechanisms. Do not introduce another task queue.

Treat local `.target` state as disposable. Reconstruct missing local state from the checkpoint, canonical handoff, branches and durable evidence. Revalidate ownership before restoring assignments; a checkpoint does not establish that a lock or worker is still active.

## Coordinate

One lead starts three workers concurrently: one for CPU usage, one for RAM usage and one for Vulkan rendering. Keep all three assignments active while eligible work remains. Resume or replace a returned worker without waiting for the other areas to finish; report blocked areas explicitly. Assign a pinned base, owned paths, hypothesis, acceptance criteria and exact gates through the [lead workflow](../../docs/workflow/lead.md#assignment-format). Assign by mechanism to avoid overlap between resource areas.

Use separate worktrees and build directories. Serialize overlapping edits and performance measurements through the lead. Never remove a live lock or kill unrelated processes.

The lead delegates implementation and measurement. Workers push assigned branches; the lead accepts, integrates and publishes to `main`.

## Run a sweep

1. Reconcile measurement defects and capacity blockers in the canonical handoff. Assign necessary repairs separately from product optimization and respect existing ownership. Incomplete or invalid runs are `NOT MEASURED`.
2. Build current source and establish one stress baseline:

   `STILRA_BENCH_PROFILE=release scripts/dev/dev just bench-stress`

3. Inspect reports and rank the three largest measured, actionable opportunities, or explain why fewer qualify. Trace root causes, research alternatives and use focused benchmarks during iteration.
4. Require at least eight alternating baseline/candidate pairs before accepting a performance claim; increase repetitions when noisy. Follow [measurement](../../docs/performance/performance.md#measurement) and [independent acceptance](../../docs/workflow/verification.md#independent-acceptance).
5. Preserve raw evidence, revision and environment identity. Distinguish isolated from integrated gains and software rendering from verified physical-GPU results.
6. Have the lead review the integrated candidate and ensure independent acceptance, required gates and the full release stress benchmark pass before publication through the existing merge workflow. Verify the published remote SHA. Never force-push.

A sweep has no required change count. Reject ineffective or regressing changes. Record measurements and percentages, revisions, environment, accepted/rejected approaches, gates, limitations, time spent and next action in the checkpoint or a linked report.

## Continue productively

While actionable work remains, select the next worthwhile experiment without waiting for another prompt. Continue after successful changes. Revisit rejected experiments only when relevant code, evidence, conditions or the approach changes.

Checkpoint after each experiment, before compaction and before yielding or ending. Publish durable restart information through the existing handoff workflow. The lead owns the canonical checkpoint; workers supply scoped evidence and branch handoffs.

When blocked or out of credible hypotheses, record `WAITING`, the reason and the exact condition for resumption. Continue other unblocked work; use supported native waiting/resumption when available. Do not claim that a prompt guarantees another run, spin on unchanged failures, bypass limits or restart after user cancellation.
