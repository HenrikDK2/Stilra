# Resume the autonomous performance goal

The lead reads [the owner's goal](GOAL.md), [performance rules](../../docs/performance/performance.md) and [investigation procedure](../../docs/performance/investigation.md). Start from current origin/main. Run from repository root.

```sh
python3 .codex/optimization/state.py
```

This replays the local journal (`events.jsonl`). A fresh checkout starts with an empty journal. Read any existing cycle records and local research (`cpu.md`, `ram.md`, `gpu.md`, `vulkan.md` and historical `latency.md`) before dispatch. Restore workers with fewer than three failures in separate worktrees and target directories. Reconcile any active entries against saved patches and remaining seconds. Resume the same attempt within its original deadline. An expired area must close. A null baseline means measurement is pending.

Use the four [specialist assignments](GOAL.md#agent-specializations). On replay, the Vulkan and display specialist inherits the former latency role’s active deadlines, failure count, reviews and pending candidates. System RAM starts with its own counter. Historical report paths and journal entries stay intact. Use only the four current role IDs for new entries.

## Product work only

**Focus only on product performance optimizations.** Each specialist runs the required measurements and correctness checks. When a benchmark, fixture, tool or environment fails, or an unrelated defect surfaces, add or update an unchecked task directly under Active tasks in [handoff](../../docs/workflow/handoff.md) in your own worktree. Include the failing command or observation, revision, impact and acceptance check. Record only enough evidence to reproduce it. Do not send a side-issue report to the lead, implement the repair or wait for a reply. Continue the next unblocked product investigation. Keep handoff changes separate from benchmarked code and checkpoint them before switching revisions.

### Lead review after every round

1. After each specialist's round, including a failed round, inspect the shared handoff and all specialist handoff changes. Also check at interruption and resume. Do not wait for all four agents or the end of the cycle.
2. Consolidate duplicate findings and defer unrelated fixes in the handoff. Only address blockers that prevent iteration. Keep repairs outside optimization scores.

## Fast iteration

The lead records one shared baseline SHA and measurement protocol. Start each specialist immediately using existing evidence. Implement one change in an isolated worktree, test correctness and compare the same targeted workload on base and candidate with `STILRA_BENCH_PROFILE=bench-fast`. Use the common lock for builds and measurements. While waiting, write code, tests or independent reviews. Limit each area to 1,200 seconds including interruptions. Save unsuccessful patches and revert only your own changes. Queue promising results within the deadline and continue. Validation can finish later.

Check staffing at continuations and completions. Resume retained specialists promptly. Record side issues for later and report only measured results or blockers. Prioritize verified gains per token. Avoid repeated research and status messages.

## Release validation for promising changes

Independently reproduce each targeted improvement. Validate the accumulated batch in a clean isolated checkout. Run one full release stress test per distinct revision on the shared base and batch, reusing current matching evidence. Never compare fast timings with release timings. Investigate regressions by splitting the batch. No preflight stress requirement applies to starting a round.

From the worktree root, run the following command with the assigned role (`cpu`, `ram`, `gpu` or `vulkan`) and cycle number. It waits for the shared lock, uses release mode and changes only the output directory. Review the mixed workload, desktop coverage, Firefox focus and profiler reports. Capture failures separately as checkpoints. Keep the product SHA fixed while the lead records local evidence.

```sh
python3 .codex/optimization/stress.py cpu 1
```

The lead copies the printed evidence directory into the same relative location in the integration checkout, reviews it, then registers each result in the local journal. Replace the example path with the actual path.

```sh
python3 .codex/optimization/state.py "$(cat .codex/optimization/cycle-1/RUN/event.json)"
```

Keep historical reports at their original paths. Replay checks each digest. Use new worktrees or clean up transferred evidence after verifying the local copy. Only a separate, repeated comparison can establish a gain.

## Cloud setup

Run `.codex/optimization/cloud-nix just bench-idle` for the standard idle suite. The wrapper enters the project dev shell. On x86-64 Linux under /workspace without system Nix it bootstraps a checksum-pinned local Nix store in /workspace/scratch using Bubblewrap. It requires curl, tar, xz, flock, Bubblewrap and access to the pinned dependencies during setup. It exposes CPU topology for slot selection and uses the host Bubblewrap binary for nested namespaces. Nix's nested build sandbox is disabled inside this temporary build environment because this runner denies setting a domain name. Use only trusted project inputs. The project sandbox still isolates tests from the network and live session. The flake supplies fonts, cursor theme and Mesa lavapipe. Keep emulated Vulkan results separate from physical GPU, VRAM and optical timing evidence.

On this cloud runner the wrapper requests positional shared-memory reads for test builds. This requires the private fixture marker and both self-copy calls to report ENOSYS. Label these runs as emulated with positional SHM. Account for extra descriptors and different import costs. Never compare them with runs using native SHM or promote them to hardware evidence.

## Coordination

One lead maintains the journal and supporting evidence. The lead [pushes to main every 20 minutes](GOAL.md#push-to-main-every-20-minutes). Record the last verified remote SHA, push time and next deadline in the local journal. On resume, check the deadline before starting a long run. Keep trial commits and evidence local. Fetch and reconcile before dispatch and before publishing. Retain the previous journal prefix. Use one exclusive machine for measurements. Serialize all performance work including independent reruns with the following lock shared by every linked worktree. Pause other builds during sampling.

```sh
flock -n "$(git rev-parse --path-format=absolute --git-common-dir)/optimization.lock" env STILRA_BENCH_PROFILE=release .codex/optimization/cloud-nix just bench-idle
```

Use the same lock for each other workload. Never measure concurrently from another clone. Share findings across roles and reserve overlapping files serially. Before starting, agree on canonical area and technique names, check aliases against all previous attempts and record the hypothesis and targeted check. Stop work on the area at 1,200 seconds even after interruptions.

## Measurement and acceptance

Freeze the integrated product SHA, CPU affinity, hardware, driver, renderer, refresh, resolution, scale, app versions, inputs, run length and build flags. Record all as part of the shared baseline. Share baseline evidence across specialists. Keep profiling overhead outside acceptance runs.

| Load | Reproduction |
|---|---|
| Idle | `just bench-idle` empty and resting desktop |
| Normal | `just bench` single foreground interaction and focus switch |
| Heavy | `just bench-stress` mixed desktop with approximately 100 windows |
| Extreme | Same seeded stress scene at 5120×1440, scale 1.15, simultaneous retiles, input bursts and rapid order reversals |

Save per-run CPU time, wakeups, PSS and retained RAM, GPU busy time, resident VRAM, throughput, missed frames, frame intervals and input to first visible frame. Report mean, P95, P99 and maximum. Label proxies. Require real hardware evidence for physical metrics. Missing data cannot clear a gate.

Before trials freeze a practical minimum for each metric and estimate the noise floor from repeated unchanged pairs. Alternate baseline and candidate order. Require a paired 95% confidence interval above the larger of noise and practical minimum for a gain. Reject regressions beyond frozen tolerances and investigate uncertain results. Require independent reproduction, identical functionality and visual quality, tests and lead verification on the latest integrated base. Recheck all metrics after integration. If main changes, repeat affected comparisons before acceptance. Keep rejected patches and rationale in the evidence record, remove only the worker's own failed edits.

## Journal protocol

Pass a single JSON object to the replay command to append an event. Every event includes cycle, role, action and note. Time is added automatically. Use notes to link local evidence under `cycle-N/` including raw samples, commands, research, revisions, plan, patch, reviewer and next step. Save partial work before interruption. Example for the initial cycle only:

```sh
python3 .codex/optimization/state.py '{"cycle":1,"role":"cpu","action":"checkpoint","note":"Waiting for the exclusive slot"}'
```

| Action | Additional fields and effect |
|---|---|
| stress | Register the reviewed release evidence from stress.py. |
| baseline | sha, metrics path. Set the shared SHA and protocol before iteration. |
| start | area, technique, base. Reserves the experiment across all agents. |
| checkpoint | Record progress or blocker. Keeps any running deadline. |
| interrupt | End an incomplete attempt without counting a completed round. Reservation remains. Supply candidate SHA as `candidate` for pending work. |
| reject | Completed round without a verified gain. Increment this agent's streak. Use `candidate` for queued work. |
| queue | Candidate sha, targeted metrics and gates paths. End the timed area without declaring a gain. |
| accept | Latest base, batch sha, candidates list, reviewers mapping from author to independent role, metrics and gates paths. Require shared release evidence on both revisions. Update baseline and reset accepted streaks. |
| restart | Only the supervisor after all removals. Supply archive and strategy paths. Preserve the journal and baseline across cycles. |

When supervisor becomes true, spawn a fresh supervisor to audit the full record, explain failures and implement strategy improvements. Archive the cycle including all agents' research, samples, attempts and checkpoints locally under the ignored cycle directory. After two successive negligible cycles investigate architecture before restart. Record the new evidence justifying any retried technique. Start four fresh agents. The lead verifies the supporting files and enforces the goal's quality gates. The journal tracks decisions and does not run benchmarks or schedule workers itself.
