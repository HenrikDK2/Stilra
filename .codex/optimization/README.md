# Resume the autonomous performance goal

The lead reads [the owner's goal](GOAL.md), [performance rules](../../docs/performance/performance.md) and [investigation procedure](../../docs/performance/investigation.md). Start from current origin/main. Run from repository root.

```sh
python3 .codex/optimization/state.py
```

This replays [the journal](events.jsonl). No running process, prior chat or local cache is required to recover a published checkpoint. Read the entire current cycle and the [CPU](cpu.md), [GPU](gpu.md) and [latency](latency.md) research before dispatch. Restore workers with fewer than three failures in separate worktrees and target directories. Reconcile any active entries against saved patches and remaining seconds. Resume the same attempt within its original deadline. An expired area must close. A null baseline means measurement is pending.

## Coordination

One lead writes events, commits supporting evidence and pushes each checkpoint to main. Fetch and reconcile before dispatch and before publishing. Retain the previous journal prefix. Use one exclusive machine for measurements. Serialize all performance work including independent reruns with the following lock shared by every linked worktree. Pause other builds during sampling.

```sh
flock -n "$(git rev-parse --path-format=absolute --git-common-dir)/optimization.lock" env STILRA_BENCH_PROFILE=release scripts/dev/dev just bench-idle
```

Use the same lock for each other workload. Never measure concurrently from another clone. Share findings across roles and reserve overlapping files serially. Before starting, agree on canonical area and technique names, check aliases against all previous attempts and record the detailed plan. Include architectural and local alternatives. Stop work on the area at 1,200 seconds even after interruptions.

## Measurement and acceptance

Freeze the integrated product SHA, CPU affinity, hardware, driver, renderer, refresh, resolution, scale, app versions, inputs, run length and build flags. Record all as part of the shared baseline. Each specialist profiles independently in their slot. Keep profiling overhead outside acceptance runs.

| Load | Reproduction |
|---|---|
| Idle | `just bench-idle` empty and resting desktop |
| Normal | `just bench` single foreground interaction and focus switch |
| Heavy | `just bench-stress` mixed desktop with approximately 100 windows |
| Extreme | Same seeded stress scene at 5120×1440, scale 1.15, simultaneous retiles, input bursts and rapid order reversals |

Save per-run CPU time, wakeups, PSS and retained RAM, GPU busy time, resident VRAM, throughput, missed frames, frame intervals and input to first visible frame. Report mean, P95, P99 and maximum. Label proxies. Require real hardware evidence for physical metrics. Missing data cannot clear a gate.

Before trials freeze a practical minimum for each metric and estimate the noise floor from repeated unchanged pairs. Alternate baseline and candidate order. Require a paired 95% confidence interval above the larger of noise and practical minimum for a gain. Reject regressions beyond frozen tolerances and investigate uncertain results. Require independent reproduction, identical functionality and visual quality, tests and lead verification on the latest integrated base. Recheck all metrics after integration. If main changes, repeat affected comparisons before acceptance. Keep rejected patches and rationale in the evidence record, remove only the worker's own failed edits.

## Journal protocol

Pass a single JSON object to the replay command to append an event. Every event includes cycle, role, action and note. Time is added automatically. Use notes to link tracked evidence under `cycle-N/` including raw samples, commands, research, revisions, plan, patch, reviewer and next step. Save partial work before interruption. Example for the initial cycle only:

```sh
python3 .codex/optimization/state.py '{"cycle":1,"role":"cpu","action":"checkpoint","note":"Waiting for the exclusive slot"}'
```

| Action | Additional fields and effect |
|---|---|
| baseline | sha, metrics path. Establish once after full validation. |
| start | area, technique, base. Reserves the experiment across all agents. |
| checkpoint | Record progress or blocker. Keeps any running deadline. |
| interrupt | End an incomplete attempt without counting a completed round. Reservation remains. |
| reject | Completed round without a verified gain. Increment this agent's streak. |
| accept | Latest base, new sha, independent reviewer role, metrics and gates paths. Replace baseline and clear this agent's streak. |
| restart | Only the supervisor after all removals. Supply archive and strategy paths. Preserve the journal and baseline across cycles. |

When supervisor becomes true, spawn a fresh supervisor to audit the full record, explain failures and implement strategy improvements. Archive the cycle including all agents' research, samples, attempts and checkpoints in Git. After two successive negligible cycles investigate architecture before restart. Record the new evidence justifying any retried technique. Start three fresh agents. The lead verifies the supporting files and enforces the goal's quality gates. The journal tracks decisions and does not run benchmarks or schedule workers itself.
