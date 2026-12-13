# Input latency and pacing evidence

Use one full release stress run per role and revision, with the [shared lock and gates](README.md). Every number below describes a protocol or a harness setting. No optimization or hardware result is assumed.

## What survives a run

The default [stress workload](../../tools/bench/src/stress/options.rs) drives 100 windows on five workspaces at 5120×1440, scale 1.15, for two rounds. Check the mix of three Firefox, four Files, six terminals and 87 fillers. The mixed, desktop and Firefox pair probes use separate sessions. Preserve their identity. Record whether the cloud wrapper uses positional SHM and lavapipe. Keep these observations separate from native SHM, physical GPU and KMS.

The [runner](stress.py) saves Markdown reports and a log. After a successful run, use the **original mixed capture** under `.target/stress/<run>/<capture>` before clean-up. Preserve `stress.md`, `frames.jsonl`, `wm.trace.json`, `profiler.json`, capture identity and available `frames.evidence.json` privately with checksums. File names alone do not prove a common session. Store derived summaries with the evidence. Run the read-only script against the directory containing the mixed `stress.md` file. The lead can run it on a copy away from active measurements.

```sh
python3 /workspace/scratch/latency-report.py "$mixed_capture"
python3 /workspace/scratch/latency-fixtures.py
```

The first command prints JSON. Exit 0 means no detected mixed-capture issues. Exit 1 flags partial observations. Exit 2 means missing or malformed evidence. Review all reports and quality gates separately. The second command checks the parser on synthetic data only. The scripts use the Python standard library. The parser expects the compact [WM Chrome trace export](../../libs/support/trace/src/profile/chrome.rs), whose timestamps are monotonic microseconds despite the display unit. Convert to integer ns before subtraction.

| Observable | What the harness actually records | Limit |
|---|---|---|
| Pointer response | [Input](../../tools/bench/src/stress.rs) times synchronous roundtrips. The [phase report](../../tools/bench/src/stress/phase.rs) gives count, median, P95, maximum and count over 50 ms. | The lag array is transient. Mean and P99 are unavailable from these quantiles. |
| Focus switching | [Matching](../../tools/bench/src/stress/evidence.rs) uses a wrapped millisecond key identifier within the pressed dispatch, or a motion and focus change inside one pointer roundtrip. Check 12 keyboard, six workspace and 48 pointer switches, consecutive reversals and late responses. | Send stamps are transient. P50 and P99 stop at focus, before visible presentation. The raw trace can separately support valid source-to-dispatch samples. |
| Firefox vs Task Manager | [Pair probe](../../tools/bench/src/stress/firefox.rs) checks real owner PIDs, 32 motions per active phase and exact crossing focus transitions. Compare stationary, within Firefox, crossing and recovery. | Do not pool with the mixed scene. Machine CPU share differs from single-core utilization. |
| Frame pacing | [Animation probe](../../tools/bench/src/stress/animation.rs) pairs one pending headless-motion with headless-composited by sequence. Use adjacent matched completions in each phase. Check sustained overlap, settled recovery and no active WM motion at idle. | Client commits can continue during idle. Headless gaps, CPU composition overruns and missed display refreshes are distinct. |
| First visible response | [Profiler attribution](../../packages/wm/stilra-profile/src/attribution/links.rs) proposes a client commit within 250 ms on the same surface. [Frame attribution](../../packages/wm/wm/src/profile/frames/surfaces.rs) can substitute dispatch when arrival is absent. | A background commit can be unrelated. Surface first_visible is its first presentation, independent of which later input caused a change. The headless result is unavailable. |

## Calculation and comparability

For each phase use its half-open monotonic interval. Attribute compose durations and miss reasons by frame_ns. Attribute completions by their completion timestamps. Exclude cross-phase gaps and count out-of-window rows. For each sorted sample array of size n, average the raw differences, use zero-based indices min(n−1, floor(p × n)) for P95 and P99 per [bench statistics](../../tools/bench/src/stats.rs), and take the maximum. Convert ns to ms once. Publish n and missing counts. A singleton yields no gap. A small sample may make P99 equal the maximum. Never average percentiles or replace missing timings with zero. Preserve phase-specific distributions across runs and evaluate paired run-level differences using the frozen confidence and noise criteria.

For real hardware, the owner records the physical input edge and first optical transition for the intended content in a common calibrated clock. Freeze the target patch, scan position, transition threshold, mode, display, action sequence and refresh policy. Match a unique event to its first visible response. Subtract the input timestamp from that response timestamp. Separately report feedback-based presentation delay by matching output generation, surface generation, commit and frame to the page flip. Discarded, coalesced, ambiguous or missing responses stay in the denominator with explicit reasons. Report timing uncertainty. A next-frame timestamp alone cannot demonstrate causality. For display pacing take adjacent presentation deltas on the same output, separating fixed refresh from VRR, and record target misses and sequence discontinuities. Do not mix idle demand gaps with animation stalls.

Flag missing probes, changed window placement, incomplete alternation, missing animation confirmation, any trace loss, clock or coverage mismatch, and frame rows that disagree with output events. Keep per-phase missing compose or source timestamps explicit. The parser never certifies first-visible latency. Inspect [profiler overhead](../../packages/wm/wm/src/profile/evidence.rs) including sampler CPU, trace-ring residency and dump blocking. The mixed harness includes profiling and can span overlapping wall intervals. Preserve its default settings. Use a separate equivalent unprofiled comparison for product acceptance and never subtract estimated overhead to manufacture a gain.

## Reproducing setup failures safely

Preserve the prior run directory and the wrapper log before another launch. The wrapper log can be overwritten. With a clean isolated checkout, an assigned slot and identical product revision, repeat the full workload only after diagnosing a change in conditions.

```sh
tail -n 80 .target/logs/bench-stress.log
python3 .codex/optimization/stress.py latency 1
```

The second command is the full reproduction for every stress row below in cycle 1. It acquires its own lock. Never nest another exclusive lock around it. Record the reason for retry, actual process exit status, last log line and partial reports. A timeout is a blocker until a complete run exists.

| Symptom or last observable | Check before the full rerun |
|---|---|
| Missing Nix or permission to launch the private sandbox | Verify [cloud prerequisites](cloud-nix), the pinned store, isolated worktree target and fixture mounts. Keep the network and live session isolated. |
| Unreadable SHM or EOF waiting for entered | Check self-copy availability and the private positional-SHM fixture. The cloud wrapper and test binary must agree. Record the different import path. Never treat a successful empty roster as proof that clients mapped. |
| Mixed header printed without further output | The header follows the WM, panel and injector handshakes. [Collector start](../../tools/bench/src/collector.rs), the launch loop and [synchronous acknowledgements](../../tools/bench/src/client.rs) can block. No mixed-session watchdog spans these operations. The next log line can be delayed until the cursor or overview probe. Silence alone does not identify a hang. Check the runner's own stage evidence and resource availability before retrying. |
| Initial panel frame, Dashboard, workspace selection, preview popup or hover missing | [Panel waits](../../tools/bench/src/stress/shell.rs) use 8 s per expected observation. The panel thread consumes WM stderr, forwarding only recognized frames and mappings. A quiet wrapper log can hide unrelated messages. Preserve the named wait and workspace. |
| Planned windows or filler placement unconfirmed | [Cold launch grace](../../tools/bench/src/stress/shell/launch.rs) is 400 ms for real apps. [Filler confirmation](../../tools/bench/src/stress_load.rs) shares 10 s across batches. Final panel count has 4 s. Compare resolved app identities, fixture access, CPU affinity and resource limits. Do not lower counts. |
| Profile stop failed or missing capture | The [mixed run](../../tools/bench/src/stress.rs) stops collection and then copies the capture. Preserve available sidecars and logs. Inspect space, reporter errors and perf availability. Retain the default profiler. |
| Desktop coverage incomplete | [Desktop probes](../../tools/bench/src/stress/desktop.rs) have a 90 s watchdog. [Settled scenes](../../tools/bench/src/stress/scene.rs) wait 8 s. [App probes](../../tools/bench/src/stress/desktop/apps.rs) allow 8 s for file creation and 5 s for selected service events. Check the last confirmed row and private fixture identities. |
| Incomplete Firefox trial | [Firefox probe](../../tools/bench/src/stress/firefox.rs) writes its current stage before blocking work. Full runs allow 8 s for the initial pair map and 90 s overall. The focused replay allows 45 s and 240 s respectively, so it cannot replace a full run. Inspect both desktop and Firefox reports because a desktop error can be deferred until after Firefox. |
| External signal or incomplete report | Distinguish wrapper termination from [internal watchdog expiry](../../tools/bench/src/external/deadline.rs), which reports a stalled probe and exits 1. Mixed workload seconds exclude setup and postprocessing. Preserve elapsed time separately. |

For a shared-memory diagnostic only, reproduce the original five-window idle failure in a separate exclusive slot. Keep this evidence separate from stress.

```sh
flock -n "$(git rev-parse --path-format=absolute --git-common-dir)/optimization.lock" env STILRA_BENCH_PROFILE=release .codex/optimization/cloud-nix just bench-idle --only cases --cases sdr-5w-prof
```

## Scheduling research

- [Sway repaint](https://github.com/swaywm/sway/blob/afc2d54e3cd3fac0b1bfa49b6fe797f8e34b56ee/sway/desktop/output.c#L322-L373) floors time until predicted refresh before subtracting the output budget. Its [per-view callbacks](https://github.com/swaywm/sway/blob/afc2d54e3cd3fac0b1bfa49b6fe797f8e34b56ee/sway/desktop/output.c#L177-L190) also account for the client's configured render time. Compare client readiness against compositor cost separately. Never delay input or suppress callbacks to improve a timing score.
- [Mutter frame clock](https://github.com/GNOME/mutter/blob/fda760cace8a8bbca4ee9e0b267d406f8a7184fe/clutter/clutter/clutter-frame-clock.c#L549-L642) adjusts the render estimate and a separate safety margin using dispatch lateness. Its target margin is bounded by a quarter refresh interval and decreases more slowly than it increases. A costly transient could affect quiet phases long afterward. Check recovery and steady-state latency separately before evaluating adaptive scheduling.

These mechanisms are research leads. Select a technique only after the required stress evidence, baseline and reservation.

## Admission audit for the full workload

The original [Python verifier](state.py) checks file hashes, log identity and completion, two mixed error strings and a desktop completion marker. Hashes establish integrity only. The [mixed reporter](../../tools/bench/src/stress/phase.rs#L255-L299) can finish successfully after writing warnings. Before registering a stress event, require all of the following from the matching capture.

1. **Workload identity.** Require the default window mix, a confirmed panel count and no `Placement unconfirmed`. Reject missing default phases, `Super+W skipped`, `Dock preview skipped`, and absent or unconfirmed Dashboard focus restoration. Check the [shell summary](../../tools/bench/src/stress/shell.rs#L265-L283). The command wrapper can truncate output, so preserve the original bench log.
2. **Trace and frames.** Reject `WARNING: incomplete coverage`, `WARNING: frame coverage mismatch`, `Frame evidence unavailable`, a missing WM trace or an empty frame log. [Mixed diagnostics](../../tools/bench/src/stress/phase.rs#L174-L205) check overwrite and row counts. Also require zero dropped events, zero lane exhaustion, full monotonic phase bounds and matching frame IDs and timestamps. Trace and frame counts alone can agree after common loss.
3. **Focus.** For cursor A/B, focus A/B and workspace, require coverage `complete`, sent = dispatched = changed = 48, 12 and 6 respectively, and reversals 47/47, 11/11 and 5/5. Reject skipped or missing rows. Keep late counts visible as outcomes. Never discard slow trials merely because they are slow. See [pair matching](../../tools/bench/src/stress/phase.rs#L74-L97).
4. **Animation.** Require `Animation coverage confirmed.` The [animation check](../../tools/bench/src/stress/animation.rs#L117-L137) needs sustained overlapping retiles across at least three input intervals spanning at least half the sent count, a resting recovery frame and no WM motion during idle. Absence of the line also fails.
5. **Other sessions.** Require complete desktop bindings, the private fixture completion line, confirmed Firefox and Task Manager PIDs and `Exact pair and pointer transitions confirmed.` Reject incomplete stage markers or malformed [Firefox rows](../../tools/bench/src/stress/firefox/evidence.rs#L168-L202). Require 32 dispatches each for control and crossing, zero exact switches for control and 32 for crossing. Validate the profiler report against the same capture. Do not rely on generic substring searches for “incomplete” because the desktop preamble contains that word even on success.

A headless run can qualify as stress coverage when physical presentation is absent. It cannot satisfy a first-visible metric gate. Zero presented timestamps and a dash for an idle phase without frames are expected there. A nonzero miss count or a hitch is an observation to compare, never a reason to cherry-pick another run.

For a second check on the default input volume, the [workload sequence](../../tools/bench/src/stress/workload.rs#L54-L119) issues 44 synchronous pointer probes per workspace and round, or 440 in actions. The reversal phase sends 2 setup keys plus 2 rounds × 6 bursts × 4 reversals, so the animation denominator must be 50. The [spawn loop](../../tools/bench/src/stress.rs#L231-L261) probes each of 100 launches and five workspace changes. Require 105 spawn probes and three [preview probes](../../tools/bench/src/stress/shell.rs#L245-L261). Check for lost or partial evidence in [report.md notes](../../packages/wm/stilra-profile/src/report/markdown.rs#L70-L127) including “Frame evidence partial”, “Trace dropped”, “Compositor ring overwrote” and missing relevant component dumps. Investigate disagreement with the mixed report before admission.
