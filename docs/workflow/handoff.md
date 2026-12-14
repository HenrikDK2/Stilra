# Project findings

Recorded findings and verification status from the revisions and repair branches below.

## RAM first pass

- [ ] Verification pending for `agent-vm-ram-first-pass`, based on `c0d06c3a8a534a1bec764c99197d92413e0b92c8`. Scope: retained shape-mask budget, JPEG buffer lifetimes, and deleted Files metadata. The other RAM audit findings remain outside this pass.
- Native regression checks cover cache limits, JPEG pixels, stable Files identities and incremental indexes. Full desktop RAM/PSS and frame-pacing acceptance remain unmeasured; the local namespace sandbox cannot create its NETLINK_ROUTE socket. The existing CI desktop/session checks and release RAM comparison remain outstanding.
- Baseline repository-wide line/quality and crate-graph violations were reproduced independently on the unchanged base; that debt predates this candidate. Sparse public Files ID lookups now use binary search after compaction; bulk sorting retains direct record indexes and paired timings show no material sort/filter regression.

## Recorded findings

The recorded Cycle 1 repair branches start from `b789e155f`; independent verification remained pending.

### Distinguish elapsed compose spans from CPU time

- [x] Verified locally in `repair/spans` with 53 profiler and 3 WM frame tests. Pending integration. The headless Firefox focus capture `20261213T010006Z-l0m6xttm` on CPU 3 reports 53% of a core for composition alone and 31.63% for the whole WM. In crossing, summed submit spans take 822 ms while all WM threads consume about 550 ms. Inspect `packages/wm/stilra-profile/src/rules/rate.rs::compose_cost` and upstream span accounting. A blocked or descheduled submission can misdirect optimization. Replay a fixture with intentional waits and verify CPU labels use scheduler time, elapsed spans retain wall units, and unsupported attribution stays unavailable.

### Preserve CPU accounting across thread exits

- [x] Verified locally in `repair/accounting` with 5 sandboxed proc tests including busy worker exit, PID reuse and missing PID. Pending integration. `tools/bench/src/proc.rs::cpu_time` sums live thread scheduler counters, skips unreadable tasks and treats malformed counters as zero. `tools/bench/src/stress/phase.rs::measure` differences those totals. Exiting threads can erase real work from a positive phase delta. Exercise one busy thread that exits mid-phase and one missing counter. Verify exited-thread CPU is retained or explicitly unavailable, and unreadable counters cannot yield a spurious gain.

### Validate cloud stress memory capacity

- [ ] Recorded branch: `repair/accounting`. The default 100-window bench-fast stress with positional SHM reached cursor trials but yielded no `stress.md`. The 16 GiB cgroup logged 12 OOM kills. An isolated scale-2 terminal resize at 5120×1440 and scale 1.15 matched both slot hashes with disk-backed and resident atlases. The atlas alone grew from 23,577,600 to 94,310,400 bytes. Validate the entire unmodified workload with zero new OOM kills, complete window and trace coverage, recorded memory and disk peaks, and independent native comparisons before interpreting any proxy gains.

### Clarify blocking-submit timestamps

- [x] Verified locally in `repair/spans` with 53 profiler and 3 WM frame tests. Pending integration. Clarify blocking-submit timestamps in headless frame reports. In
  `.target/focus-gap/firefox/20261213T010006Z-l0m6xttm/frames.jsonl`, all
  325 frames report calibrated `gpu_done_ns < gpu_submit_ns`. Frame 119
  records 2472847158180 and 2472864121639 ns respectively. The exporter
  (`packages/wm/wm/src/profile/frames/timeline.rs`) uses the end of the
  submit call. Software drivers may finish GPU work before that call returns.
  This makes subtracting those fields unsuitable for GPU elapsed time.
  Document submission entry versus return and test both synchronous and
  asynchronous traces. Verify consumers avoid negative or silently clamped
  derived durations while preserving the original timestamp evidence.

### Preserve source timestamps for latency analysis

- [x] Verified locally in `repair/timing` with 11 sandboxed Firefox tests including timestamp replay and missing events. Pending integration. The 5120×1440, scale 1.15 Firefox focus replay (`20261213T010006Z-l0m6xttm`)
confirmed all 32 crossings and 32 control motions. All 64 WM pointer dispatches
had zero source nanoseconds in `arg3`. The protocol timestamp in `arg0` is
only precise to milliseconds. [The focus report](../../tools/bench/src/stress/firefox/evidence.rs)
uses transient send times to emit P50 and P99. The saved trace cannot recover
the exact mean, P95 or per-input delays. All 325 headless frames lacked a
presentation timestamp, so dispatch and focus cannot establish visible latency.

Preserve per-input monotonic injection and roundtrip timestamps with phase
and sequence in the benchmark evidence. Verify offline matching reproduces
both existing percentiles and all exact owner, switch and control counts.
Report missing matches explicitly. Keep presentation latency unavailable
until a separate physical display run supplies matched visibility evidence.

### Mixed session placement

- [ ] Recorded branch: `repair/handle`. Confirm every planned window and filler enter at startup. Observed 11 and 45 unconfirmed respectively.

### Mixed animation coverage

- [ ] Recorded branch: `repair/indicator`. Only 3 of 50 intervals overlapped. Require sustained overlap with the original input sequence.

### Firefox setup

- [ ] Recorded branch: `repair/firefox`. All 11 isolated tests and 28 combined stress tests passed locally. Full verification pending. No settled pair dump. Recheck full exact transitions in the combined run.

### Context focus timeout

- [ ] Recorded branch: `repair/focus-contract`. Intended behavior recorded in `6f858b34c`. Frozen-clock tests pending. Reconcile the context focus indicator timeout. The focus indicator
  contract in `docs/behavior/behavior-windowing.md` and the comments in
  `wm/tests/journey_windows_indicator.rs` expect roughly 0.9 seconds.
  `packages/wm/wm/src/render/animation/indicator.rs` sets `HOLD_NS`
  to 1.6 seconds. The Firefox focus trace above shows the final 480-pixel
  fade burst beginning 1.587 seconds into settle. Confirm the intended
  timeout and align the contract, implementation and frozen-clock tests
  for both keyboard and pointer switches, refocus and modifier hold.

### Handle occlusion

- [ ] Recorded branch: `repair/opaque-child`. Check whether an opaque subsurface hides the default focus handle.
  In the same trace, 113 separate 480-pixel settle clips paint Firefox
  parent 8 then child 5 with a full opaque declaration (scene flags 3).
  `render/gpu/scene/draw.rs` draws the handle inside the parent pass.
  This may hide the mark despite focus changes. Existing indicator journeys
  exercise outline style. Reproduce with an opaque child covering a tiled
  window, verify screenshots at a frozen visible instant and after timeout,
  and ensure the handle remains visible where required without painting
  over unrelated windows, changing hit tests or leaking excluded captures.

### Partial Files traces

- [ ] Recorded branch: `repair/files-sampling`. Four Files reports lack CPU samples in the mixed capture. Check process lifetime and observer loss and verify representative recording on a full run.

### Software cursor alpha

- [ ] Recorded branch: `repair/cursor-alpha`. Verify alpha blending of software cursors over overlapping damage.
  `packages/wm/wm/src/render/gpu/cursor.rs::sdr_sprites` clips once per
  dirty rectangle, `libs/platform/sys-vulkan/src/vk/mirror.rs` preserves
  the list and `display_overlay.rs` blits each sprite over prior draws.
  Overlapping clips could double-blend translucent edges. The mixed disk
  diagnostic has 45 over-canvas action frames proving overlaps are possible,
  but does not establish a visible cursor error. Compare a stationary
  half-alpha cursor over overlapping and disjoint damage to a single full
  repaint, verify movement leaves no stale pixels, and cover HDR and
  capture exclusions separately.

### Refresh Task Manager RSS tooltip within a grouped row

- [ ] Recorded branch: `repair/tooltip`. In Task Manager, `src/runtime/protocol/input.rs:71–81` returns on pointer moves if the row hit and inspected time are unchanged. `src/paint/table.rs:58–66` also depends on whether the pointer is over column 4 of a grouped row. A move across columns can leave the summed-RSS note missing or stale until another repaint. Reproduce in paused grouped view after animations settle. Move within one row into and out of the memory column. Verify the correct tooltip appears and clears immediately, including old and new tooltip damage on alternating buffers, without repainting every same-cell move.

### Preserve missing data for infinite sparkline samples

- [ ] Recorded branch: `repair/task-input`. At `303c0d169`, `libs/toolkit/ui/src/widgets/sparkline.rs::paint` promises that nonfinite observations break the curve. Both the single-sample guide and multi-sample mapping clamp before the rasterizer filters nonfinite values. Positive and negative infinity consequently become valid high and low readings. Verify that either infinity and NaN produce the same pixels as None for a lone sample and for a gap between valid readings. Keep finite out-of-range observations clamped and preserve the behavior of SparklineTrend.
