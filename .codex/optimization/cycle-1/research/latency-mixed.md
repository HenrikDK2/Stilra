# Cycle 1 latency investigation · mixed desktop

Diagnostic only. The WM identified itself as `6acd86273`. The local replay used disk-backed filler atlases, positional SHM and llvmpipe LLVM 21.1.8 on a 5120×1440 headless output at scale 1.15. Source directory `.target/stress/disk-check/20261213T010045Z-v5337lau`. Use `capture.json`, `stress.md`, `frames.jsonl`, `wm.trace.json` and `profiler.json` together. The trace reports zero loss and no lane exhaustion. The summary records 11 unconfirmed windows, 45 unconfirmed filler placements and overlap in 3/50 animation intervals. This cannot qualify a baseline or start an attempt. No display presentation is measured.

## Reconstructing input delay

Group WM trace events by their start in each half-open phase. Convert Chrome microseconds to ns. Use nonzero protocol milliseconds in arg0 of pointer-dispatch with arg1 set and pressed key-dispatch with arg2 set. Exclude 20 zero-time synthetic action pointers. This recovers the 105 spawn and 440 action probe counts. In this short capture the monotonic timer does not wrap. Treat each send as an interval from its protocol millisecond up to the next millisecond. That timestamp precedes socket delivery. It cannot prove the display descriptor was ready.

| Phase | Dispatches | Whole send interval inside submit | GPU completion handler returned after send interval, then another submit before dispatch |
|---|---:|---:|---:|
| Spawn | 105 | 13 | 36 |
| Focus A/B | 12 | 3 | 0 |
| Workspace | 6 | 5 | 0 |
| Cursor A/B | 48 | 5 | 0 |
| Animations | 50 | 43 | 2 |
| Actions | 440 | 212 | 104 |

For the last column, match each submit to its enclosing compose and latest preceding WM event-handler. Require token `1 << 60`, a handler end after the entire send interval, and submit completion before dispatch. All 104 qualifying action probes have distinct intervening frames. Those frames account for **90.03 s of elapsed compose**, including 84.76 s of submit. For 61 probes the handler ended over 10 ms after the entire send interval. These are elapsed spans, not CPU or recoverable time. A further five probes ended their send interval between handler return and compose. Keep dispatch latency distinct from the 20,404.43 ms worst action roundtrip.

The action probe at protocol millisecond 2641416 arrived in the timeline of the previous GPU completion. Relative to the start of that millisecond, its handler ran from −16.919 to +568.278 ms. Frame 1412 started composing at +568.922 ms. Its 18,099.91 ms compose included 3,997.00 ms upload and 13,970.66 ms submit. Client dispatch began at +18,669.164 ms and the pointer dispatch at +18,714.184 ms. Software-driver scheduling and memory pressure may contribute. Another case, frame 1598, spent 15,384.07 ms in submit.

## Ranked product opportunities

1. **Check for pending client requests before another long compose.** High potential, medium implementation risk. The [main loop](../../../../packages/wm/wm/src/run.rs#L183-L306) consumes one event at a time. [GPU completion](../../../../packages/wm/wm/src/render/gpu/mod.rs#L114-L177) retires work and returns straight to frame preparation. For 97/104 action probes the very next event-handler was token 2 carrying that pointer. Their intervening compose totaled 86.31 s. The same condition held for 13/36 spawn and 2/2 animation probes. Investigate consuming at most one immediately ready normal token with [Poll::try_wait](../../../../libs/platform/sys/src/event/mod.rs#L102-L105) before preparing the next frame. Preserve normal handler accounting, cleanup and drag processing. Do not privilege display clients. Wayland backend 0.3.17 dispatch_all_clients itself loops until empty (src/rs/server_impl/common_poll.rs:81–109). Keep the prior serial snapshot and pre-compose input flush. Do not drain recursively, reorder buffered seat events or starve hardware input. Validate readiness and recheck client fairness under a flood. One pass cannot unblock an ongoing driver call. The native KMS path has a separate flip loop and requires separate evidence.
2. **Pace focus-only redraws.** Medium potential, lower implementation risk. [Every pass](../../../../packages/wm/wm/src/state/pass.rs#L13-L16) advances [the color fade](../../../../packages/wm/wm/src/render/animation/advance.rs#L125-L168). A conservative proxy requires 480 or 960 damaged pixels matching [the handles](../../../../packages/wm/wm/src/render/outline.rs#L219-L238), no surface uploads, GPU completion trigger, no intervening focus change and the same absolute 8,333,333 ns refresh bin as the preceding submit. This identifies 383/523 focus, 152/297 cursor and 255/1,021 action submits, totaling 430.06, 185.76 and 512.83 ms elapsed respectively. Handle identity is inferred. Preserve first and final samples, retargeting, unrelated damage, callbacks and native refresh cadence. Test context, disabled and always-on indicators and rapid reversals. The independent Firefox diagnostic also showed 97 one-handle submits over 134 ms, spanning just 17 refresh bins.
3. **Decouple blocking submission.** Highest structural cost. [Record and submit](../../../../packages/wm/wm/src/render/gpu/compose.rs#L292-L345) blocks the dispatch thread. Frame 1143 had 803.42 ms of submit inside 803.58 ms compose. Moving Vulkan submission requires queue synchronization, buffer lifetimes, ordered callbacks, loss recovery and KMS deadline proof. Defer until native evidence distinguishes driver stalls from software-renderer contention. GPU owns changes to upload volume.

Before selecting anything, obtain the required clean full release run. Freeze the same mix and renderer, alternate unchanged and candidate pairs and apply the shared noise and confidence rules. Require exact dispatch, owner, focus and callback order, unchanged visual output at presentation times, all animation intervals and placement gates, and no new latency tails, starvation or resource regressions. Confirm independently on hardware before inferring visible latency improvements.

## Event-loop safety checks

For those 97 action probes, the intervening compose median was 176.59 ms. The next Wayland handler took a median 1.43 ms, P95 365.26 ms, maximum 1,881.17 ms and outlasted the preceding compose in six cases. Input reached dispatch a median 0.13 ms after the handler began. A single token can still be expensive. In `wm.wakeups.json` across the whole capture the GPU complete handler spent 10.378 s elapsed and 1.142 s on CPU, while Wayland clients spent 30.535 s elapsed and 7.296 s on CPU. Keep scheduler effects in scope.

Test a nonblocking lookahead only after retiring a real completion. Execute at most one further normal handler before committing to a draw. Reuse its usual token accounting. Keep serial and queued-pointer hints through the batch and ensure all protocol updates flush. Preserve the [seat check and watchdog](../../../../packages/wm/wm/src/backend/mod.rs#L52-L69). Do not defer dispatch of a captured token across code that could deregister its descriptor. If there is no immediate work, draw as usual. Include empty poll, concurrent client and timer readiness, repeated client requests, pending lock/seat changes, surface destruction and device loss. Verify one completion per submitted callback with the cursor tests in [GPU callbacks](../../../../packages/wm/wm/src/render/gpu/callbacks.rs#L172) and [KMS timing](../../../../packages/wm/wm/src/backend/kms/timing.rs#L246), and the input ordering cases in [testing/pass.rs](../../../../packages/wm/wm/src/testing/pass.rs#L191). Native [KMS dispatch](../../../../packages/wm/wm/src/backend/kms/dispatch.rs#L46-L118) uses token 6 for page flips and vblanks and 7 for repaint deadlines. Neither is equivalent to the observed headless completion. Avoid a blanket extra dispatch at either deadline.

[Weston’s repaint handler](https://github.com/wayland-mirror/weston/blob/15df6f60341f94c6501db812c5d2ec7b029251b3/libweston/compositor.c#L4863-L4918) applies newly unblocked transactions before deciding which outputs to repaint. [Wayland’s event loop](https://github.com/wayland-mirror/wayland/blob/f2ecaa61a3a82944ae069de5413104ab7ba2109f/src/event-loop.c#L998-L1066) takes up to 32 ready descriptors, handles timers first to avoid cancellation and checks for removed descriptors before invoking each source. These examples support a final ready-work check before repaint and illustrate why stale events are dangerous. Stilra uses numeric tokens, so preserving one immediately dispatched token is simpler than retaining a vector across arbitrary state transitions.

## GPU damage overlap and the remainder of action delays

Join the 97 action probes to frame IDs, then to `scene-cover` arg3. Sum arg0 for each frame and subtract the 7,372,800-pixel canvas, flooring at zero. Of 45 action frames with excess area, 18 were also in the 97. Those 18 included frames 1412, 1598 and 1722, with 126 clips, minimum overlap 22.89 MP, 65.039 s elapsed compose, 60.080 s submit and 44.499 s generic GPU scene. The remaining 79 probes still had 21.271 s intervening compose. The largest clip came last in all 18 cases. Each list either exceeded 16 output rectangles or contained a pair whose summed area reached the canvas area minus 128 Ki pixels. The [small-list merge](../../../../packages/wm/wm-gpu/src/coalesce.rs#L67-L101) could not leave such a pair with a near-canvas clip. This supports investigating the fragmented fallback. No coordinates prove containment. Frame 1412's earlier clip covers only 310,558 of the 7,663,198 total pixels. Retain the last equivalent draw, preserve later decoration order and compare output bytes. Re-measure on the integrated revision since the GPU and scheduling opportunities overlap.

The 440 action pointer waits are disjoint. Clip each to the time from the end of the protocol send bin until dispatch, flooring at zero. The resulting 155.285 s minimum aggregate contains the following non-overlapping thread-1 spans.

| Span | Seconds |
|---|---:|
| Compose | 142.842 |
| Wayland client handlers | 4.579 |
| GPU complete | 2.949 |
| DMA and SHM ready | 2.316 |
| Wayland flush | 0.934 |
| Profile control | 0.784 |
| All other, including untracked time | 0.881 |

Nested SHM row operations cover 2.791 s within client handlers and 1.063 s within DMA and SHM ready handlers. CPU independently reproduced these figures. In the 1.881 s client handler starting near 2666896 ms, five 868,000–936,576 byte copies each took at least 68 ms before the pointer at +1.638 s. Positional SHM can magnify those delays. The separate spawn phase's largest non-compose wait occupied 3.659 s in one client handler.

Join the same action waits to `wm.cpu.json` samples of thread 4 with token `1 << 60`. Resolve WM stack addresses against the original bench-fast binary using the recorded map offset and executable ELF segment virtual address. Of 39 overlapping samples, 15 were destroying textures and 15 were dropping orphan host pixels, including 14 in Mapping destruction. Both pass through [Canvas::reap_completed](../../../../libs/platform/sys-vulkan/src/vk/canvas.rs#L153-L162). This small CPU sample does not allocate the 2.949 s wall time by cause. Consider only retirement that can move behind pending input without changing completion checks, loss recovery, buffer releases or peak memory. A whole frame of deferred resources could worsen pressure in this workload.

Using the tighter criterion that the largest clip leaves no more than 131,072 canvas pixels outside, 14 of the 32 excess-area frames intersect those 97 action probes. These 14 have 77 clips, at least 10,856,105 repeated pixels, 60.170 s compose, 55.226 s submit and 41.102 s generic GPU scene elapsed. The CPU specialist found 138 pitched-route sub-MiB records in the 768 KiB–1 MiB group attributable to resized filler buffers. The positional fallback can turn row copies into per-row system calls. A native comparison is essential before changing copy thresholds.

Only 53/97 delayed client handlers had a pointer-delivery, key-dispatch or focus-change marker. They account for 75.77 s of intervening compose. The other 44 account for 10.54 s. [Early delivery](../../../../packages/wm/wm/src/state/pass.rs#L51-L73) requires a changed serial or queued pointer frame plus pending damage. A handler can still change serial for other reasons. Earlier dispatch alone cannot establish earlier roundtrip or visibility. Preserve batching of plain protocol syncs, event order and normal callback delivery. Check [Xwayland synchronization](../../../../packages/wm/wm-xwayland/src/server.rs#L216-L237) once for each token, including when another event is immediately available.

## Sensitivity of one-token lookahead

Classify by the elapsed duration of the immediately preceding GPU completion handler. Thresholds below are retrospective filters, not tuning results. Each wait is counted once. Frame preparation and actual socket readiness can change if event order changes.

| Minimum elapsed completion | Action completions meeting filter | Delayed probes with next token 2 | Their intervening compose |
|---|---:|---:|---:|
| None | 1,021 | 97 | 86.31 s |
| 1 ms | 325 | 76 | 81.75 s |
| 4 ms | 204 | 62 | 80.13 s |
| One 120 Hz period | 116 | 46 | 73.90 s |
| Two periods | 70 | 36 | 71.99 s |

A one-period trigger would have avoided all 523 focus and 297 cursor completion checks and all but one of the 80 idle checks while still covering much of the long action delays. It would require two regular monotonic clock reads around a completion. Never branch on profiler-only clocks or measurement flags. Use an actual output period and test refresh changes. Do not select a fixed duration from one noisy software-rendered trace. A candidate must preserve normal scheduling on short completions, callbacks, fairness, and data-dependent safety under sustained traffic.

## Pretrial event-order checks

Use a real nonblocking poll with deterministic ready descriptors in the product's unit tests. No sleep thresholds. Trace handler starts, ends, draws and client receipt. Keep the existing process-watchdog checks, especially [many short dispatches](../../../../libs/platform/sys/src/event/watchdog/tests.rs#L64-L77) and [idle waits](../../../../libs/platform/sys/src/event/watchdog/tests.rs#L50-L63).

| Input at completion | Required behavior |
|---|---|
| Empty queue or below the selected guard | No blocking call, draw and flush as usual. |
| One ready client | Finish prior fence and feedback once, handle client once, schedule commits, deliver ready input in wire order before a slow compose. |
| Timer, ready client and another completion | Serve at most one further normal token before a draw opportunity. Respect the poll order. Do not retain tokens across deregistration. |
| Buffered seat transition, lock or exit | Honor the existing seat/exit checks. Never expose a stale frame or lose a transition. |
| Pending pointer, crossing and reversal | Flush held motion to the old target before leave. Preserve relative input and the first motion on the new target. |
| Device loss or abandoned submission | Skip lookahead unless a frame really completed. Keep retry, release and recovery paths intact. |

A timer event or client dispatch can itself be costly. Check that the added work never turns an otherwise on-time repaint into a late one on the physical path. Watchdog and scheduling phases must remain correct even if the second handler exits or errors. Normal KMS deadlines are not an optimization target for this diagnostic.

## Tighter GPU cross-review

In the 14-frame intersection all 14 frames missed the headless compose budget. Each last clip covers the full height. Widths are 5,069 (10 frames), 5,083 (2), and 5,106 (2). For each earlier area A, enumerate every positive integer height h ≤1,440 dividing A with w=A/h ≤5,120. No feasible earlier width exceeds that frame's final width F. A full-height subtractor therefore cannot split an earlier clip across both sides. Sum each earlier clip's minimum possible h × max(0, w + F − 5,120). Of 63 clips, 62 give positive lower bounds. The sum is **8,152,861 pixels** removable by subtracting the final clip and preserving at most one remainder. This differs from the bounding-union calculation because earlier clips may also overlap each other. Frame 1411 contributes 4,492,172 pixels. Frames 1412 and 1598 contribute only 309,690 (4.04% of scissored pixels) and 277,203 (3.51%). The full 32-frame control reproduces the GPU specialist's 35,366,652 pixels. No frame-time estimate follows.

## Input delays without overlapping long submissions

For every matched frame use calibrated `gpu_done_ns` minus `stages_ns.gpu` as the start of the GPU interval. Exclude an input if its interval from the beginning of the protocol send millisecond through dispatch intersects either a GPU interval or a host submit longer than the frame's refresh period. This filter uses observed spans only. It cannot rule out indirect resource pressure. A late handler starts after the end of the send millisecond. Timing sums use only time after that end, flooring each at zero. Associate each dispatch with the next compose that starts after dispatch and has a matching frame record. A miss means the frame has a miss reason. This is temporal association, not proof the frame responds to the input.

| Trial | Inputs retained | Late handler entries | Next misses for late entries | Next misses for others | Distinct next frames | Minimum aggregate dispatch delay |
|---|---:|---:|---:|---:|---:|---:|
| Spawn | 53/105 | 30 | 30/30 | 23/23 | 8 | 5,166.85 ms |
| Actions | 116/440 | 68 | 43/68 | 16/48 | 113 | 704.51 ms |
| Cursor A/B | 46/48 | 18 | 0/18 | 0/28 | 46 | 26.45 ms |
| Focus A/B keys | 11/12 | 5 | 1/5 | 1/6 | 11 | 43.36 ms |
| Within Firefox | 24/32 | 5 | 1/5 | 6/19 | 23 | 11.56 ms |
| Firefox crossings | 11/32 | 9 | 6/9 | 1/2 | 11 | 36.24 ms |

In spawn 4,756.46 ms of the retained aggregate overlapped Wayland handlers. Many probes share the same following frame. In actions, 254.53 ms overlapped Wayland handlers, 166.31 ms GPU completion handlers, 75.38 ms flushes and 134.88 ms compose. The largest retained mixed keyboard wait was ≥35.17 ms, including 17.43 ms in prepare-draw and about 12 ms outside attributed spans. Check scheduler contention before changing the keyboard code.

Upload-free 480/960-pixel composes consistent with handle fades overlap 19.04 ms in Firefox crossings, 22.08 ms in mixed cursor, 92.12 ms in actions and 7.71 ms in mixed keyboard focus. Within-Firefox movement has no such overlap. Requiring in addition a GPU-completion trigger, the previous submit in the same absolute refresh bin and no intervening focus change leaves 15.02 ms in mixed cursor, 29.48 ms in actions and zero in Firefox crossings or mixed keyboard focus. A precise same-tick pacing rule might reduce redundant work but these captures cannot establish a common dispatch gain. Preserve retargeted samples and check active and settle phases separately.

## After focus change

For all 32 Firefox crossings and all 48 mixed cursor dispatches the same Wayland handler contained a pointer-driven focus change. The first subsequent Wayland flush started before the first subsequent compose. In [pointer routing](../../../../packages/wm/wm/src/input/pointer.rs#L268-L297), enter and leave can set the queued frame flag without a `pointer-delivery` marker. Absence of the marker alone cannot prove missing receipt. Check actual client events.

| Proxy | Firefox crossing | Mixed cursor |
|---|---:|---:|
| Dispatch to focus median | 0.030 ms | 0.063 ms |
| Focus to next flush start median | 0.095 ms | 0.445 ms |
| End of input handler to next compose median | 4.135 ms | 0.554 ms |
| Prior GPU completion handler intervened | 32/32 | 35/48 |
| Aggregate time in intervening GPU completion handlers | 69.928 ms | 8.914 ms |
| Aggregate time in intervening flushes | 61.477 ms | 10.944 ms |

Across the entire Firefox session `wm.wakeups.json` reports 326 GPU completion events, 152.940 ms elapsed and 11.732 ms CPU, with maximum per-event CPU of 0.301 ms. Delays while blocked or descheduled dominate. Additional flushes and focus-handler micro-optimizations are low priority. Keep native scheduling and CPU isolation separate from this pinned diagnostic. The next compose remains a proxy and does not establish visible response.

## Reproduction and stricter queued-input evidence

From the specialist worktree after a run, pass a completed capture directory with `wm.trace.json` and `frames.jsonl`. The [offline checker](check_latency.py) reads local mixed `stress.md` or the enclosing Firefox report. It expects one output, calibrated GPU timestamps, one period and compact WM Chrome events. It reports unmatched submits separately. In the mixed run frame 2357 submitted but did not complete inside the captured trace. It is absent from frame comparisons.

```sh
python3 -B .codex/optimization/cycle-1/research/check_latency.py "$capture" 5120 1440
```

With **no submit of any duration** intersecting the send-to-dispatch interval, 51 spawn probes remain (28 late handlers, 5,154.978 ms aggregate minimum), 30 action probes (11 late, 313.741 ms), 13 mixed cursor probes (none late), 18 within Firefox (none late) and zero Firefox crossings. Additionally excluding long calibrated GPU intervals leaves those counts unchanged. The 51 spawn probes share seven next frames, all missed. Five animation key waits overlap each other. Do not interpret aggregate per-event latency as wall time.

Among the 97 action probes, 59 send bins ended over one refresh before the completion handler returned (75.969 s intervening compose). Sixteen ended more than 100 ms earlier (39.265 s). The [keyboard sender](../../../../packages/wm/wm-bench/src/keyboard.rs#L152-L167) flushes its connection before acknowledging a key. The [driver](../../../../tools/bench/src/stress.rs#L98-L117) reads that acknowledgment, waits the programmed interval and then requests a pointer probe. The checker matches all 120 key presses to their [positions](../../../../tools/bench/src/stress/workload.rs#L56-L89) in ten 44-probe blocks and verifies the minimum delays. For **13 of the 97**, that already-flushed key was dispatched only in the same post-compose handler as the pointer. Their intervening compose totaled 61.596 s, including frames 1412 and 1598. This establishes outstanding client input without relying on pointer socket timing. It does not prove which epoll token would have been next under a changed schedule.

The checker adds the configured key-to-pointer wait to the time from the end of the pointer millisecond until completion handler return. This is a conservative lower bound on time since a successful key socket flush under the recorded workload. Each of the 13 cases has at least 3.164 ms pointer headroom and 45 ms programmed wait. Thus the key had already been flushed for at least 48.164 ms. Frames 1412 and 1598 have at least 612.277 ms and 57.185 ms respectively even using the shortest wait. These are elapsed queue opportunities only. Missing presses, probes or implausible pair timing invalidate the key pairing.
