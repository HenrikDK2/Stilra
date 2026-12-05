# Performance

Read before designing or optimizing a hot path: input, dispatch, commit, render, effects, decode, panel/wallpaper drawing, service events, startup. Base rules: [phase1 Performance rules](phase1.md#performance-rules). Threads: [ADR 0002](decisions/0002-pixel-worker-threads.md). GPU/zero-copy: [ADR 0003](decisions/0003-zero-copy-and-gpu-renderer.md). Bench: [benchmarks/README](benchmarks/README.md). Speed comes from algorithms, data layout and skipped work, never denser code ([code-style.md](code-style.md)).

## Hot-path checklist

- Read the applicable design, behavior and architecture rules before changing the path.
- Trace ownership, event order and teardown from source to destination. Count copies, conversions, allocations and retained bytes.
- Reuse readiness signals and buffers. Skip unchanged, hidden and off-view work. Give each wake an fd or deadline.
- Keep blocking work off latency threads. Bound queues, memory and work per dispatch. Check disconnects and partial setup.
- Verify behavior in headless flows. Measure baseline and change with matched workloads, builds and affinity.
- Report latency at 1080p and 5120x1440 where applicable, plus CPU, memory, wakeups and release size. Include tail latency, regressions and tradeoffs.

## Design checklist (answer in report)

- Data flow: source -> each copy/convert -> destination. Target one copy of large data.
- One owner, one source of truth per datum (ed5d6b6).
- Change rate: unchanged input costs a lookup, not a rebuild.
- Budget: µs at 1080p and 5120x1440, share of 8.33 ms.
- Skip hidden, unchanged and off-view work.
- Memory: peak, retained bytes, owner and release point.
- Wakeups: idle 0, with an fd or deadline per wake.
- Interfaces independent of CPU, shm, dmabuf or GPU storage.

## Latency thread

- At 1080p on CPUs 1,9 (`a607d0ee`), wm was inside the poll wait when the sender timestamped each of 300 key presses. The first return was Wayland token 2 in every case. No earlier token consumed time after send. The virtual keyboard batches modifiers, press, release and modifiers into one flush. This row bypasses the KMS device batch reader. On the slowest press (179.82 µs), send to poll return took 29.8 µs, return to key dispatch 35.4, dispatch to queue 11.2, queue to flush entry 36.5 and flush entry to receipt 67.0. Across command-to-ack windows, the main thread accumulated runnable delay once (4.51 µs), and the receiving client's runnable delay was 6.84 µs p99. These scheduler counters bracket a wider interval than delivery. They give no basis here for changing token order or raising thread priority.
- A separate three-session probe timed the main thread from epoll return to the next wait and counted libc allocation calls and voluntary context switches. All 300 key turns made one allocation call and had zero voluntary switches. Median/p99 wall time was 17.66/49.08 µs and thread CPU time was 17.57/49.00 µs. Timing malloc in another 300 turns found one 384-byte request per turn at 0.11/0.58 µs p50/p99. The Rust Wayland backend reserves 32 epoll events (384 bytes) in `dispatch_all_clients` each turn. The probes include their own overhead. Uncontended lock cost remains inside thread CPU time.
- Eight alternating release comparisons on CPUs 1,9 used the 1080p competitor key row (100 presses per session). Median run p50/p99 was 22.88/36.75 µs for wm and 23.43/37.37 µs for sway-pixman. Run p99 ranged from 29.27 to 77.42 µs for wm and from 29.85 to 111.97 µs for sway. The earlier seven-run p99 gap did not recur. Deferring the virtual keyboard object ID lookup until an input method was present measured 22.98/47.53 µs. The independent Stage 2 key gate passed, but 1080p key p99 rose from 57.76 to 67.94 µs and the two-size round scored −12.14%. The trial was reverted.
- At 1080p, the competitor key row measures the sender timestamp through the receiving client's key handler. In three 100-key headless traces on SMT siblings 1,9, pooled p50/p99 in µs were 22.40/134.77 from send to wm key dispatch, 0.95/5.37 to queue, 5.51/19.06 to the flush call, and 11.59/115.16 from that call to receipt. These spans include scheduler delay and their percentiles do not add. An extra flush before cleanup lost in eight alternating release-build pairs: median run p99 rose from 50.78 to 89.40 µs. Keep the existing batch flush.
- Fixed game and key-to-flip rows use the same headless fake KMS clock for software and Vulkan. For composed Vulkan frames, the first eligible modeled refresh follows render fence completion. Flip times exclude physical scanout and panel response.
- At 120 Hz, measure key receipt separately from client drawing and flip. In the 5120×1440 fixed-refresh software fixture, the key handler immediately rewrites 29.5 MB for full damage. Under CPU load its draw alone took 9.3–9.7 ms p50 in repeated captures, longer than the 8.33 ms refresh. Updating 8×16 pixels in the same handler put key-to-modeled-flip near 8.27 ms. Keys arrive just after the previous callback in this fixture.
- For a new layer, match its requested callback object to its first buffered commit. In 100 opens per size at 1080p and 5120×1440 each, the small control, OSD probe and portal picker probe all scheduled the first tick on the first refresh boundary after composition. At 5120×1440 the OSD took 14.030/23.206 ms p50/p99 from commit to callback, including 3.113/7.135 ms composition and 4.103/8.152 ms from frame submission to tick. Picker composition took 14.095/30.918 ms. The probes explicitly request a callback.
- Use single-pixel scrims and bounded dialog SHM at integral scale. For unblurred scrims, SIMD solid-row blending cut software composition p50/p99 in ms at 1080p from 4.786/5.572 to 0.992/2.258 for OSD and 2.670/3.216 to 0.628/1.358 for picker. At 5120×1440 the rows fell from 17.972/20.630 to 3.468/8.005 and 16.785/18.957 to 3.773/6.751. Eight alternating pairs of 16 opens used a tiled underlay (base `9985a156`, CPUs 1,9). Report medians across runs, with p99 taken as the slowest of 16. Frames matched exactly with and without the underlay on both renderers.
- Blend a solid GPU quad and upload only dialog pixels. On the empty 5120×1440 desktop, median Vulkan recording through submit took 0.286 ms for OSD and 0.628 ms for picker, or 0.534 and 1.236 ms through fence. Software solid-row blending uses a 512-byte temporary source and the existing framebuffer without extra retained storage or wakeups.
- At 5120×1440 and 120 Hz, 40 opens per original software full-buffer probe measured OSD/picker p50 in ms at 5.829/8.183 for ARGB SHM import, 2.517/3.643 for paint, 5.635/5.441 for callback pacing and 0.016/0.020 from tick to client. Capture and DMA release each rounded to 0.000 ms (CPUs 1,9).
- With fake flips constrained to occur after submission, the 5120×1440 trace below used three sessions of 1,000 key presses on CPUs 1,9. Values are median session p50/p99 in ms. Across the loaded full-damage sessions, 1,040 keys missed their first refresh. The client issued 584 commits after that boundary. Only four of the 1,040 frames reached the fake backend before that boundary. The client-to-backend span includes transport, scheduling and commit processing.

| Key response stage | Idle | CPU load |
|---|---:|---:|
| Virtual key → wm dispatch | 0.014/0.019 | 0.012/0.037 |
| Dispatch → keyboard event queued | 0.001/0.002 | 0.001/0.002 |
| Queued → flush entry | 0.006/0.006 | 0.003/0.004 |
| Flush entry → client receives key | 0.015/0.021 | 0.010/0.339 |
| Client receives key → client commit | 3.549/5.747 | 7.096/8.582 |
| Client commit → backend ready | 0.029/0.071 | 0.076/1.699 |
| Backend ready → latch | 3.649/4.109 | 1.230/7.299 |
| Latch → modeled flip | 0.993/0.994 | 0.994/0.995 |
| Modeled flip → client receives callback | 0.017/0.032 | 0.015/1.335 |
| Key → modeled flip, full damage | 8.261/8.266 | 8.269/16.603 |
| Key → modeled flip, 8×16 damage | 8.263/8.267 | 8.271/8.277 |

- Move blocking work to a worker over a revocable lease. Validate results on readiness without waiting or retrying on unrelated events (main thread 1769 -> 5 µs/frame, DmaBuf share p99 17068 -> 3586 µs).
- Split idle-turn jobs into bounded steps with a resumable cursor (stall 8.67 -> 0.26 ms).
- Queue heavy jobs on a worker with eventfd readiness. Band parallel work (screenshot 51 ms at 5120x1440).
- Retire final mappings on a bounded worker after client flush. Drain result-free completions on the next release (5120x1440 commit delivery 12.76 -> 0.51 ms, reclaim 12.11 -> 0 ms on dispatch, +7024 B on bf795b3a, +7840 B after c1d54a5d, lead-approved).
- Threads only via the shared pool, only when single-thread SIMD misses budget, min 16384 px per job (f15899e).

## Damage and redraw

- Cull covered or off-view work first (a35617a 9.95 -> 1.85 ms/frame).
- Reuse the opaque full-output image when the first overlay forces full damage. Fullscreen software picker compose p50 fell from 4.718 to 2.777 ms at 1080p and 9.243 to 5.380 ms at 5120×1440 (eight alternating pairs, base `7cec187d`, CPUs 2,10). Wide OSD p50/p99 repeated at 15.745/20.709 → 15.453/19.655 ms. The lead accepted +208 executable bytes under a 2,192 B allowance. Reuse retains no extra pixels. Skipping resize padding alone did not speed up the picker.
- Skip background writes under opaque swipe pixels when capture needs no underlay. With a committing video client, software compose p50 fell from 348 to 217 µs at 1920x1080 and 2104 to 1259 µs at 5120x1440. The lead accepted 336 extra executable bytes for the 38–40% gain.
- Merge overlapping translated damage when the union is exact and the renderer benefits (Vulkan swipe compose p99 5.82 → 5.28 ms at 5120x1440, eight pairs from bf795b3a). The wide Vulkan gain justified 864 extra executable bytes. The all-renderer trial widened the software frame-gap tail on repeat.
- Process only what changed; a move or resize touches old + new area (d5e9bcf 170 -> 10 µs).
- Unchanged input sends no update, damage or request (65b8155 45 -> 0 requests).
- Write a buffer slot only for damage not yet written to it (portal CPU 32.0 -> 20.5 µs/frame).
- Retain a uniform backdrop per buffer slot when its color and content bounds match (ca1ee95f 5120x1440 thumbnail repaint p99 13.473 -> 7.926 ms).
- A fast path checks every condition that forces the slow path; a mismatch flips state and drops caches each frame (45e4f3e7 319 -> 5.1 ms).
- Fast paths for special content need a size threshold and ~0 cost on miss (24d8186).
- Clamp an effect's input to the area it fills (rail blur 335 -> 4.6 µs/frame).
- Reconcile only changed objects; build tables and indexes once, keep them across unchanged reloads (73074b9).
- Specialize exact ratios and unscaled cases: own loop, blend straight from source, no per-row gather (software retile 4365 -> 1987 µs).
- Mostly-empty masks (rings, outlines): blend the edge and corner parts only, never scan the interior (ring 912x80 px 24 -> 6.5 µs).
- Benchmark display overlay passes while readback is active. Narrow Vulkan ring passes preserved pixels but raised the best of eight 5120x1440 shared compose p99 from 69.35 to 77.58 ms on lavapipe.
- Cull clipped shape parts before looking up masks (5120x1440 panel geometry best-of-eight p99 133.75 -> 113.28 µs).
- Key files read by many consumers: keep only the group and keys used, drop other-locale keys unallocated (182 `.desktop` full scan 4.2 -> 2.75 ms).

## Caches and lazy resources

- Key derived results on every input that affects them and nothing else; keep transient state out of keys; include analyzer version for analysis (378c07e 1305 -> 1.7 µs; 3f91b76e 3.90 -> 0.38 s).
- Cache what is drawn, pre-scaled and premultiplied, drawn 1:1 (64 px icon 131 -> 4.4 µs); rasterize vectors once per (source, size, scale).
- Lookups with borrowed keys allocate nothing on hit; remember misses and search likely places first (icon miss 50 -> 9 ms).
- Optional heavy resources (icons, fonts, indexes): no startup or draw-time IO; queue misses, show a fallback, load one item per idle turn, repaint dependents (picker open 0.32 -> 0.20 s).
- Load the driver for the selected device first and fall back to discovery if it is unavailable (eight alternating Vulkan runs, 1080p idle startup 190.275 -> 104.630 ms, 5120x1440 192.456 -> 102.504 ms; +7,536 stripped bytes approved, measured with matching workspace benchmark build flags).
- Prefer a system-shipped index to probing; walk trees by device and inode, cache per-directory stamps, stat only directories on warm start (font scan 64.1 -> 1.5 ms).

## Move less data

- Data flow is source -> destination with one copy of large data; write into the final destination, no staging (5396d0d 19.8 -> 5.7 ms).
- Limit scratch allocation and upload to the area content can touch; fill uniform surroundings directly (bd9338e3 5120x1440 menu first commit p99 30.647 -> 19.630 ms).
- Preserve solid surfaces through import and draw. Use bounded content buffers with solid surroundings (925d581f at 5120x1440, first commit p99: power menu 19.813 -> 2.281 ms, picker 23.336 -> 8.502 ms; thumbnail refresh 9.279 -> 5.856 ms).
- Reuse a released SHM buffer across repeat opens with a byte cap and an idle deadline (picker reopen 5120x1440 p99 7.728 -> 5.268 ms, 8 MiB cap, +4,328 KiB shared PSS returns to baseline after 30 s).
- Share solid draw kernels across callers. The approved 3,472 B release increase avoided full-image expansion and texture upload (2b160742, 5120x1440 software p99 12.232 -> 4.409 ms and lavapipe 91.908 -> 30.208 ms). Measure fresh opens, underlay commits and bounded dialog redraws separately. Eight AB/BA pairs of 16 OSD cycles per layout and size (base `62c5ef57`, CPUs 2,10) tested a shared vector blend for solid colors. Frames matched on software and lavapipe. Wide tiled software underlay commit p50/p99 went from 2.144/2.921 to 2.001/3.223 ms. The OSD gate passed at −656 B and the software round scored −0.93%. Adding tiled coverage splits and bulk restores held wide fullscreen open p50 near 12.78 ms, scored −5.63% and added 1,456 B. A dedicated vector blend added 208 B and scored −14.97%. Drop these trials.
- Leave fresh zeroed pixels untouched where content never writes (cd7511c0 5120x1440 calibration first commit p99 18.097 -> 7.261 ms).
- Reuse matching input storage as output, for every buffer type (d707a86 482 -> 26 µs).
- Stream large inputs in rows or chunks (f523004); align bulk-copy destinations like the source (4d0bdd4 10.11 -> 1.70 ms).
- Batch syscalls, never by widening data; no helper call per row (9cb8e8e p99 3210 -> 20 µs after revert).
- Write bulk pixels to shared memory through a mapping, not pwrite; shrinkable pools need a fault guard (13.0 -> 1.0 ms).
- Never read GPU memory with the CPU; a display-plane buffer is not copied, its acquire fence goes to the kernel (535571e4 766 -> 30 µs).
- Side consumers read where the hot path put data; the hot path never writes a second copy (0.3 vs 278 µs).
- Pinning wrappers cost ms at create: only for consumers that need them, off the latency thread (1.7 ms / 7 MB).

## Hold less memory

- Reuse scratch while active; shrink when the consumer leaves (fb40dde 28.13 -> 0.02 MiB).
- Queue recurring worker jobs by value in reusable storage. Portal frames skip the job wrapper allocation after queue warmup and keep the existing completion signal.
- Bound every cache by entries and bytes; report retained bytes (33b57b7 31.5 -> 4.0 MB).
- One loaded copy per font file, shared by every family that falls back to it (panel PSS 11150 -> 8884 KiB, startup min 13.6 -> 12.8 ms).
- Free large data after its last consumer or its idle deadline; dedicated mappings return pages, heap may not (44933b5 29 -> 0.8 MiB; idle portal PSS 10,800 -> 6,444 KiB).
- Prepare large data just in time; drop cold source pages after a complete import (a5e8134 57 -> 1 MiB; 5120x1440 Vulkan idle PSS 114.811 -> 95.262 MiB, +408 stripped bytes approved).
- Retain only what output does not already preserve; reclaim only storage the next update will not rewrite (f201ce90 2463 -> 713 µs).
- Release pages a side consumer wrote once when its stream idles (PSS 87.5 -> 59.4 MiB).
- Store uniform data compactly; size tables by measured bytes and cache fit (3cb3c97 172 -> 30 KB).

## GPU

- Merge GPU damage into few boxes and batch upload barriers (effects off 1080p 1.64 -> 1.32 ms). Measure bulk staging through frame completion and check software neighbours. Eight AB/BA pairs of 1,000 scaled commits (CPUs 6,14, `25c06634`) tested bulk copies of full-width damage and reuse of damage scratch and image metadata. Vulkan p99 fell from 1.845 to 1.813 ms at 1920×1080 and 4.681 to 4.462 ms at 5120×1440. Software 1920×1080 p99 rose from 9.349 to 9.525 ms (seven pairs slower). The trial passed the gate (−1,352 B) and was dropped at the +2.29% area stop. The slowest wide trial p99 sample took 5.465 ms, with 2.202 ms from recording through fence handling, including 0.939 ms recording.
- Keep filter intermediates on the GPU; refilter only cells under changed input (blur redraw 6.22 -> 1.90 ms).
- Upload at source size and sample at draw time. Build scaled CPU pixels on demand. On headless Vulkan at scale 1.5 (CPUs 6,14, baseline `a607d0ee`), alternating pairs of 1,000 commits cut p99 from 11.188 to 4.210 ms at 1920×1080 (eight pairs) and from 34.777 to 4.350 ms at 5120×1440 (three pairs). Both Vulkan rows won all eight short pairs. The eight short 1080p software pairs measured p99 at 10.619 and 10.504 ms. Maximum Vulkan RGB error was one level under bilinear filtering. The lead approved 5,032 B of executable growth within a 5,144 B allowance.
- Move per-tap math to the CPU or a recurrence; shared reductions get their own pass (re-blur 1.90 -> 1.77 ms).
- No renderer fallback for transient content: a fallback repaints the whole output (close animation 3176 -> 116 µs/frame).

## Wake less

- Idle is 0 wakeups; every wake has a named fd or deadline (5ade0c6).
- Timers: absolute deadlines on a monotonic grid, armed only while work is pending; re-arm only when the deadline moves earlier (1ae8bd75).
- Skip redundant syscalls (same timer value, empty flush); disarm idle watchdogs (c62e835).
- Retry refused work on a paced deadline, never on completion or a past deadline (40b62fd2 1725 -> 0 empty cycles).
- Reuse receive buffers; accumulate partial reads (ccff6cd).
- Product timeouts honour the test time-scale from the first commit.

## Compute faster

- Run independent verification steps in parallel and share expensive inputs (3f91b76e, 10.96 -> 3.41 s).
- Run wall-budget interaction flows with optimized code and dev assertions. Serialize full checks across worktrees so their builds and flows do not overlap (d4a86a86, panel detail 910 -> 183 ms).
- Cut complexity first (2aa4c4a 228 -> 58 µs). Tabulate independent channel transforms per tuning change (1080p night shift p50 60.0 -> 2.1 ms, +1728 B approved). Cache exact interpolation passes in their original order (1080p software ICC p99 17.55 -> 15.34 ms on SMT siblings, +1.13 MiB per SDR profile).
- Filter candidates before searching for matches (3f91b76e, 1.59 -> 0.23 s).
- Reuse existing kernels, pools, caches (5375da2); parse in one streaming pass into borrowed slices (3.10 -> 2.73 ms).
- Keep full-frame SIMD exact through scalar tails and packed quantization (5120x1440 PQ ICC p50 83.0 -> 59.6 ms).
- Test pixel caches on flat and high-entropy content (1080p ICC p50 8.0 -> 7.0 ms browser, 20.0 -> 21.4 ms video; shared atomic memo 16.2 -> 18.1 ms video; rejected).
- Size packed interpolation lanes for exact weighted sums and preserve rounding at each pass (5120x1440 scale-1.5 Vulkan commit p99 50.19 -> 40.47 ms).
- Measure shader lookups against arithmetic on the target GPU (5120x1440 night shift 3.13–3.39 -> 3.88–3.96 ms; rejected).
- Pass hot-kernel inputs as separate arguments, not a struct (b167ceb1 +5 % rejected).
- Slice `==` on small blocks calls `bcmp` each; an xor/or fold vectorizes inline.
- Baseline x86-64 (SSE2) has no vector 32-bit multiply: the packed-lane translucent blend runs scalar. `-C target-cpu=x86-64-v3` cut a 912x80 px fill 47 -> 18 µs (frame 1187 -> 392 µs); per-channel u16 (47 -> 68 µs) and two-pixel u64 (47 -> 77 µs) rewrites lost. Fix needs a runtime-dispatched AVX2 kernel or a build flag.
- Re-time readability refactors of inner loops; hoist invariant fields (bbf277e).
- Accumulate separable taps across contiguous rows in tap order (5120x1440 cold blur 237.95 -> 147.87 ms, +840 B lead-approved). Time warm hits too (2ffd9788, cached blur compose 4.84 -> 4.85 ms).
- Prewarm large static wallpaper blur off the software render thread. Repaint with the result only when its backdrop generation still matches. The lead approved an 18,664 B release size allowance. The shared worker and tile construction use 13,992 B of that allowance against `25c06634`.
- Coalesce broad wallpaper damage behind one background build and show the current unfiltered wallpaper while waiting. Eight alternating software pairs per row on CPUs 7,15 from `3d073b2d` used seeded wallpaper and browser content. Cold and live-update captures matched exactly after blur settled.

| Measure | 1920×1080 | 5120×1440 |
|---|---:|---:|
| Cold compose p50 (ms) | 7.43 → 5.60 | 24.38 → 22.11 |
| Fade compose p50/p99 (ms) | 17.00/28.27 → 1.23/4.63 | 61.97/103.79 → 6.03/15.95 |
| Fade frames over 8.33 ms per session | 75 → 0 | 73 → 30 |
| Fade CPU per client frame (ms) | 19.52 → 15.30 | 69.18 → 47.42 |
| Fade PSS (KiB) | 68,461 → 62,243 | 225,376 → 223,435 |

- Wide pending paint took 6.66 ms in a cold trace. About 14 ms of startup frame setup and restore preceded paint. Cold idle context switches over 250 ms stayed at 1 per run at 1080p and 0 at 5120×1440.
- Eight alternating wide Stage 2 client-frame pairs with 1,000 samples per run put effects-off p50 at 3.748 → 3.784 ms and effects-on p99 at 22.512 → 22.740 ms. Effects-off sessions had the same thread list and median wake count (2,010) on both builds. The timing and resource gates passed. The lead approved the executable-size exception of +2,728 B (5,314,728 → 5,317,456 B against `3d073b2d`). After rebase, `just build` added 2,712 B (5,314,224 → 5,316,936 B against `d1b73100`). The client-frame round scored +8.78%, below the 10% continuation threshold.

## Measure honestly

- Measure in the same slice: timing plus identical-output check; bench row ships with the feature (p50/p99, CPU, PSS, idle wakeups, 1080p and 5120x1440).
- Assert the measured path and time deferred work separately from dispatch (rotated 5120x1440 SHM p99: 13 µs dispatch/completion, 5.87 ms worker).
- Measure slot copies apart from paint before changing buffer history (panel volume smoke 0.84–1.14 µs copy vs 41–49 µs rail paint).
- Realistic content and a neighbour scenario; synthetic only as labelled extras; no benchmark-only tricks (b33492c revert).
- Time GPU recording through fence (0.94 vs 1.90 ms) and commit through callback (308 -> 67 ms). Split out refresh pacing (120 Hz resize grid 4.28 ms, callback transport 0.12 ms).
- Time producer buffer creation separately from import (2ffd9788, resize ack to commit 36.5–40.9 ms, SHM copy 4.3–4.6 ms). Reuse pools and copy damage for unchanged layouts. Rounding capacity up did not reduce copy time.
- Split each refresh interval at client commit and end it at flip completion. At 5120x1440 under CPU load, 1327 of 1524 missed first vblanks preceded the client commit. Only five had a repaint timer armed for that vblank.
- A GPU frame has a ~120 µs kernel floor (empty submit to sync_file wake).
- Start idle samples after startup settles. The first frame callback can reach the client before the compositor parks. After a 100 ms warmup, eight wide software pairs all measured zero wakes per 2 s and median PSS of 62,401 → 62,405 KiB. Keep a peer connected when measuring subscriptions.
- Loaded machine: alternate old/new ≥ 8 times, compare minimums (8d6cf10); never build or lint during a bench (p99 1657 -> 14 µs).
- Separate cold first use from steady work. Keep build artifacts for warm verification (7b10dd9a, 54.778 s cold and 0.045 s warm). Attribute launch costs with traces and time them untraced (d7011445, warm compiled keymap cache prototype: X11 connect-to-map 57.60/58.49 -> 46.41/46.80 ms at 1080p/5120x1440). Stock Xwayland 24.1.15 uses a build-time compiler path and exposes no compiled keymap input. Query pipelining and direct reads yielded no repeatable win (7b8d6d7f).
- Report cost vs target; a miss becomes a leftover with a profile hint.

## Bench and optimization workflow

See the [bench slot reference](benchmarks/README.md) for the slot allocator.

- `just bench [quick]` uses private headless sessions and pinned CPU slots. Concurrent benches use free slots and queue when full. `WM_BENCH_SLOT=none` reserves the machine.
- Feature slices skip benchmark runs unless the brief overrides. Hot-path changes add or extend a bench row and run only `--smoke`; collect numbers in optimization. Feature reports answer the design checklist and name bench rows added.
- Optimization and perf slices measure before and after once on a fixed base; record its SHA. Remeasure after rebase only if main changed measured paths. Smoke-test edited scenarios before full runs. Report known-bug failures without rerunning.
- Once a feature works and is committed, lead starts a fresh optimization agent. Profile, measure latency, CPU, memory, wakeups and binary size, then cut waste. Commit each kept change separately with before/after numbers. Report the measurement table and rejected tries.
- Work in rounds of several tweaks. When summed percentage gains from round start across latency, CPU time, RAM, GPU time and wakeups fall below 10% (binary size is reported, never counted), report and move to the next area.

## Keeping this file current

- Cap: ~2000 words. Over cap: merge or delete before adding.
- Record every generic finding from any slice, including rejected tries, as a rule, evidence or disproof.
- New finding: first extend an existing rule; replace its evidence only with a stronger one. Add a line only for a new principle.
- Write each rule as a principle any component can apply (wm, panel, portal, libs, apps); no file or function names. `just lint` flags source paths and scope operators.
- One line: imperative, then one evidence ref (`SHA before -> after unit`). Details go in commits and `benchmarks/`.
- Remove or correct disproved rules, citing the commit.
- Measured commits state before -> after with units. Lint requires a branch commit updating this file or a `Perf-doc: <why not generic>` trailer. Report `perf doc: <SHA | reason>`.
