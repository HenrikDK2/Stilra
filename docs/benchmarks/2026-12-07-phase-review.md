# Performance phase review, 7 December 2026

## What the round bought

Through local main `365e6058`, ten product optimizations landed. Four further commits added latency measurements or their supporting fixture. The three assignment-cleanup commits in the same range belong to another request. Pending handoffs and the private Xwayland experiment are excluded from the ten. Headless measurements establish improvements in specific workloads. This round did not establish a physical input-to-photon improvement.

The agents used profiling. The most productive investigations connected a measured cost to work the component could actually avoid. Profiling also ruled out changes: parked compositor timers accounted for no recurring wake, and X11 seat handling was too small to justify tuning. The expensive pattern was moving directly from a measured interval to a large experiment before establishing how much of that interval the proposed change could remove.

## Coverage and cost

The table uses the last available cumulative token-usage event per performance-agent rollout, including archived sessions, sampled during closeout. Output includes reasoning tokens. Calls count recorded function-call items; one call can run several commands. The values exclude lead, design and cleanup sessions. They measure consumption, not billing or the fraction wasted.

| Assignment | Output tokens, thousands | Function calls | Evidence and disposition at cutoff |
| --- | ---: | ---: | --- |
| Latency 1 | 99 | 127 | Joined GPU fences, synthetic flips, callbacks and Wayland flush. Two diagnostic commits landed. No verified change to game latency. |
| Latency 2 | 236 | 109 | X11 key and motion receipt benchmarks landed. Early flush worsened wide Vulkan key p99. Subsequent native seat, evdev and mixed-focus profiles found small owned spans. |
| Pacing 1 | 162 | 84 | Blur tile builds occupied 87–88% of software drag composition. CPU fell 3.8–4.1%. Fixed-refresh and dual-output investigations closed without timer edits. ICC trial regressed both sizes. |
| Pacing 2 | 213 | 97 | Located a CPU-side SHM upload cost. Both bulk-write batches failed guards. Firefox geometry drift delayed the resize baseline; corrected runs attributed 95.57% of integrated wide effects-on compose to blur. |
| GPU 1 | 179 | 174 | Narrowing the ring patch to clear batching kept a 44% RADV overlay gain and removed a lavapipe regression. Separate blur shader gain queued. |
| GPU 2 | 122 | 131 | Rotated capture page retention landed. Wide RADV delivery p99 fell from 13.73 to 8.36 ms. Separated CPU upload from GPU time in the log investigation. |
| GPU readback successor | 61 | 35 | Continued prepared work after context cap. Packed capture staging cut RADV GPU time about 9%; pixel checks covered first frame, partial damage and untouched pixels. |
| Active CPU 1 | 215 | 206 | Dispatch batch fell within noise. Stock driver work and socket waits limited attribution. Retained SHM candidate depends on two other import changes; incremental gain still needs verification. |
| Active CPU 2 | 173 | 274 | Files wheel CPU fell 4.4% narrow and 8.6% wide. Pulse accounted for about 15% of panel CPU, but the wide result failed to reproduce. |
| RAM 1 | 84 | 130 | Procfs attributed 16–22% of compositor PSS to the terminal's source mapping. Integrated software PSS fell 16–21%. Optional extra gate lacked its flow-client fixture. |
| RAM 2 | 200 | 255 | Files thumbnail pruning and lock repaint banding landed. A later panel probe found 2.45 MiB of duplicate font data with explicit files and zero in default idle. Its active smoke timed out, so no paired gain was established. |
| Startup 1 | 160 | 163 | Traced two XKB compilations; isolated package cut first-map time 29–32%. Seek catalog trial stayed within noise over 512 launches. Screenshot trial improved first map but raised compositor CPU. |
| Startup 2 | 209 | 194 | Profiled Files enumeration, metadata, font scanning and face loading. Small-directory and cold-launch guards rejected batches. No Files startup change landed by cutoff. |
| Wakes 1 | 152 | 202 | Identified profiling itself as an idle wake source. Later direct software SHM import batching cut opaque fullscreen CPU 47% narrow and 20% wide. |
| Wakes 2 | 168 | 176 | Minute-edge profiling isolated greeter repaint work. Tick CPU fell 34–41% with unchanged switch counts. Dashboard sampler improvement queued separately. |

Across 15 rollouts this snapshot counted 2.43 million output tokens, including 0.94 million reasoning tokens, and 2,357 function calls. Input counters totalled 1.479 billion tokens, including 1.467 billion cached. Repeated context accounts for most input traffic. These counters do not identify which tokens were necessary. To reproduce, select the phase's 15 worktree paths in active and archived Codex rollout JSONL, deduplicate session IDs, and take each final `token_count.info.total_token_usage` once. Summing cumulative events within a session would greatly overstate usage.

## Where time went

1. **The dispatch plan exceeded measurement capacity.** I launched two agents for each of seven categories from the same baseline. They could read code concurrently, but several needed the same quiet CPU pair, GPU and memory bandwidth. One greeter ticket waited 1,640 seconds for about 468 seconds of measured work. A Windows gate waited 1,265 seconds for 49 seconds of tests. These are elapsed queue delays; they do not prove token consumption during the waits. Their consequence was longer-lived branches, more coordination and results arriving against older main.
2. **I spent extra verification on merge order.** Files scrolling passed its checks, then needed a second rebase while unrelated commits advanced main. The final patch was identical by range-diff. Four SHM investigations separately touched direct import, source residency, retained import and upload. Each was individually plausible. Isolated baselines left the incremental benefit uncertain once the other patches landed. Reserve integration order before the expensive comparison and use a single combined-tip gate.
3. **Some profiles identified a wait rather than instructions to optimize.** A callback after flush includes client scheduling. A synthetic flip excludes physical scanout. A sampled surface ID does not identify the upload source. Repeatedly adjusting functions inside such spans had a low ceiling. Seat handling reached at most 5.1% of median native delivery. Even eliminating the whole measured handler could not explain most latency. One boundary probe or a documented hardware dependency was the appropriate result.
4. **Fixture faults consumed scarce timed slots.** A missing OSD companion stopped the window test, a missing flow-client stopped an optional integrated gate, and Firefox twice remained at 500×200. Two untimed setup drags restored all 24 wide compose joins. Timed runs need an untimed check of actual geometry, binaries, sample joins and frame content using the exact launch path. Compilation success cannot establish these properties.
5. **Bundling unrelated mechanisms made failures expensive to interpret.** Grouped ring repair increased wide lavapipe time by roughly 29 µs; clear batching alone retained the RADV win. Packed lock backdrop storage and a small scratch band initially traded memory for 25–67% more redraw CPU; a larger band with the original storage passed. A short targeted comparison of the risky mechanism can distinguish these cases before a full matrix. Exact pixels and tail guards remain essential.
6. **I repeatedly requested another target after a terminal result.** After sound negative findings, agents often restarted research, built a new fixture and joined the queue again. The lead also repeated handoff summaries back into the conversation. These were management costs. A rejected experiment earns its cost when it closes a ranked question; it does not automatically justify opening the next one.

## How to judge the next wave

Use the existing ranking to choose a few independent questions. For each, record the user-visible metric, baseline, attributable share, likely removable fraction and first decisive experiment. For example, a handler consuming 15% of CPU with an estimated 20% removable cost has a ceiling near 3% of total CPU. Compare that estimate with paired variation before spending a full matrix. This arithmetic applies to additive CPU costs; quantiles and overlapping wall spans need matched event traces.

At wave close, report product gains, useful diagnostics, rejected candidates and unresolved hardware questions separately. Record agent token counts, queue time versus run time, redundant gates and fixture failures. Compare the next wave on the same basis. Fewer tokens alone would be a poor result if accomplished by dropping pixel checks or hiding a tail regression.
