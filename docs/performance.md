# Performance

Read before designing or optimizing a hot path: input, dispatch, commit, render, effects, decode, panel/wallpaper drawing, service events, startup. Base rules: [phase1 Performance rules](phase1.md#performance-rules). Threads: [ADR 0002](decisions/0002-pixel-worker-threads.md). GPU/zero-copy: [ADR 0003](decisions/0003-zero-copy-and-gpu-renderer.md). Bench: [benchmarks/README](benchmarks/README.md). Speed comes from algorithms, data layout and skipped work, never denser code ([code-style.md](code-style.md)).

## Design checklist (answer in report)

- Data flow: source -> each copy/convert -> destination. Target one copy of large data.
- One owner, one source of truth per datum (ed5d6b6).
- Change rate: unchanged input costs a lookup, not a rebuild.
- Budget: cost target in µs at 1080p and 5120x1440, share of an 8.33 ms frame.
- Skipping: how work is skipped when hidden, unchanged or out of view.
- Memory: peak and retained bytes; who frees each buffer, when.
- Wakeups: idle 0; name the fd or deadline behind every wake.
- Interfaces independent of where data lives (CPU, shm, dmabuf, GPU).

## Do less work

- Cull covered or off-view work first (a35617a 9.95 -> 1.85 ms/frame).
- Process only what changed; move/resize touches old + new area (d5e9bcf 170 -> 10 µs).
- Fill a buffer slot only when new damage arrived since the last write, not for its own stale damage (portal CPU 32.0 -> 20.5 µs/frame).
- Fast-path eligibility checks every condition that forces the slow path; a mismatch flips state and drops caches each frame (45e4f3e7 captured HDR compose 319 -> 5.1 ms).
- Unchanged output: no updates, damage or requests (65b8155 45 -> 0 requests).
- Retain results; redraw only changed parts (cached icons 1306 -> 0.9 µs).
- Cache derived results keyed on every input that affects them and nothing else; keep transient state (hover, focus) out of keys; keep entries across events that don't change their inputs, and keep each recurring variant (378c07e 1305 -> 1.7 µs; drawer reopen 3167 -> 1741 µs).
- Cache lookups with borrowed keys allocate nothing on hit; cache what is drawn, not search intermediates (`stilra-ui` `Text`).
- Optional heavy resources (icons, fonts): no startup or draw-time IO; queue misses, show fallback, load one item per idle turn, repaint dependents. On-demand surfaces never trigger a system font scan (picker open 0.32 -> 0.20 s).
- Bound negative lookups: search likely places fully, the rest exactly; remember misses (icon miss 50 -> 9 ms).
- Prefer a system-shipped index over probing; read it with positioned reads (icon loads 9.17 -> 3.17 ms).
- Walk trees by `(dev, inode)`, not `canonicalize`; cache per-directory `(dev, inode, mtime)` and stat only directories on warm start (font scan 64.1 -> 1.5 ms).
- Build tables, indexes and rules once at load; keep them across unchanged reloads (d361c64).
- Reconcile only objects that changed (73074b9).
- Clamp an effect's input to the area it fills (rail blur 335 -> 4.6 µs/frame).
- A filter moved to the GPU keeps its cache: retain intermediates (blurred grid cells per surface) on the GPU, refilter only cells under changed input (Vulkan blur redraw 1080p 6.22 -> 1.90 ms to fence).
- GPU pays per draw, copy and barrier, not per pixel: merge damage into few boxes before recording (2x overdraw allowed), copies only where rects tile (Vulkan effects off 1080p 1.28 -> 1.08 ms).
- No renderer fallback for transient content (animations, snapshots): a fallback repaints the whole output every frame (Vulkan close animation 1080p 3176 -> 116 µs/frame).
- Per-tap shader math moves to the CPU or a recurrence; shared input reductions (cell averages) get their own pass (Vulkan full re-blur 1080p 1.90 -> 1.77 ms).
- One barrier per frame after all uploads, not one per copy; the previous submission completing orders the first copies (Vulkan effects off 1080p 1.64 -> 1.32 ms).
- Fast paths for special content need a size threshold and ~0 cost on miss (24d8186).
- Exact integer resample ratios get their own loop (2093 -> 628 µs).
- A moved but unscaled window blends straight from its source row, no per-row gather; stretched rows reuse the last gathered row (software retile 1080p p50 4365 -> 1987 µs).

## Move less data

- Cache pixels pre-scaled and premultiplied; draw 1:1 (64 px icon 131 -> 4.4 µs).
- Reuse matching input storage as output, for every client buffer type (d707a86 482 -> 26 µs; udmabuf 4f3bd98f 713 -> 28 µs).
- Write into the final destination; no staging copy (5396d0d 19.8 -> 5.7 ms).
- Stream large inputs in rows or chunks (f523004).
- Align bulk-copy destinations like the source (4d0bdd4 10.11 -> 1.70 ms).
- Batch syscalls, but never by widening data: whole-row damage lost (9cb8e8e p99 3210 -> 20 µs after revert). No copy helper call per row (5bcb169d 3497 -> 2463 µs).
- Write bulk pixels to shared memory through a mapping, not pwrite; pools that may shrink use a SIGBUS guard (13.0 -> 1.0 ms).
- Check paced tail latency, not only transfer time (a1e3204).
- Bench rows assert the path their name claims; a stale earlier path hid a 3.6 ms copy (desktop_zero_copy.py).
- Never read GPU memory with the CPU (ADR 0003).
- A buffer on a display plane is never copied into compositor memory; readers copy lazily, and its acquire fence goes to the kernel, not a CPU wait (535571e4 emulated KMS 766 -> 30 µs commit->present).
- Side consumers (capture, readback) read data where the hot path put it; the hot path never writes a second copy (0.3 vs 278 µs).
- udmabuf wraps existing pages but pins all at create (1.7 ms / 7 MB): only for DmaBuf consumers, off the main thread.

## Hold less memory

- Reuse scratch while active; shrink when the consumer leaves (fb40dde 28.13 -> 0.02 MiB).
- Bound every cache by entries and bytes; report retained bytes (33b57b7 31.5 -> 4.0 MB).
- Free large data after its last consumer; dedicated mappings return pages, heap may not (44933b5 29 -> 0.8 MiB).
- Prepare large data just in time; no preloading (a5e8134 57 -> 1 MiB).
- Retain only regions output doesn't already preserve; drop cold source pages after import (3d25804 114.9 -> 58.7 MiB).
- Reclaim only storage the next update will not write again (f201ce90 2463 -> 713 µs).
- Peer pools a side consumer wrote stay resident: when the stream idles, the worker `madvise(DONTNEED)`s them once; no per-frame cost (static 5120x1440 share wm PSS 87.5 -> 59.4 MiB).
- Store uniform data compactly (a662585 73 -> 47 MiB).
- Size tables by measured bytes and cache fit (3cb3c97 172 -> 30 KB).

## Wake less

- Readiness and completion fds in the existing loop; no polling, no blocking main-thread waits (5ade0c6). Buffer a peer still reads: watch its sync_file, never retry on the next unrelated event (DmaBuf share p99 17068 -> 3586 µs).
- Side copies of a reused frame run on a background worker over a revocable lease; the main thread pays µs, latency pays ms (main thread 1769 -> 5 µs/frame). Same for any rewritable source (window copy 754 -> 2 µs).
- Size-scaled setup and teardown (udmabuf pinning, populated unmaps) on the worker; main thread validates, announces on completion (DmaBuf pool 8.1-15.5 ms -> 10-60 µs).
- Timers: absolute deadlines on a monotonic grid, armed only while work is pending (f8ad845).
- Split idle-turn jobs into bounded steps with a resumable cursor (stall 8.67 -> 0.26 ms).
- Skip redundant syscalls (same timer value, empty flush); disarm idle watchdogs (c62e835).
- Deadline pushed later per event: re-arm only when it moves earlier (1ae8bd75).
- Retry refused work on a paced deadline, never on completion or a past deadline (40b62fd2 1725 -> 0 empty cycles).
- Reuse receive buffers; accumulate partial reads (ccff6cd).
- Product timeouts honour `WM_TEST_TIME_SCALE` from the first commit.

## Compute faster

- Complexity first (2aa4c4a 228 -> 58 µs).
- Parse key files in one streaming pass into borrowed `&str`; no quadratic section lookup (3.10 -> 2.73 ms).
- Reuse existing kernels, pools, caches (5375da2).
- Precompute per row, span or table, not per element per frame (2b2c9e3).
- Rasterize vectors once per (source, size, scale) at target size.
- Full-frame kernels: SIMD with scalar tail and identical output in the first version (1820b42 16.6 -> 1.35 ms); shared crates use autovectorizable loops. `#[target_feature]` helpers, check asm for leftover calls (f551c3ab).
- Pass hot-kernel inputs as separate arguments, not a struct (b167ceb1 +5 % rejected).
- Threads only via the stilra-sys pool, only when single-thread SIMD misses budget, min 16384 px per job (f15899e).
- Re-time readability refactors of inner loops; hoist invariant fields (bbf277e).
- One-shot heavy work on an event-loop process: worker thread + eventfd; band the data for parallel encode (screenshot 51 ms at 5120x1440).

## Measure honestly

- Measure in the same slice as the change: timing plus identical-output check.
- GPU frames count from recording to fence completion (`gpu-compose-ns`); recording time alone hides GPU work (blur redraw 0.94 vs 1.90 ms).
- A GPU frame has a kernel floor: an empty RADV submit takes ~120 µs from queue to sync_file wake, so tiny updates cannot match a 2 µs CPU compose on that metric.
- Idle samples start after the last frame settles; a GPU frame's fence and callback timer otherwise land in the window (Vulkan panel idle 8 -> 0 wakes/10 s).
- Bench row ships with the feature: p50/p99, CPU per frame/event, PSS, idle wakeups, at 1080p and 5120x1440.
- Realistic content (`WM_BENCH_CONTENT`, partial damage) and a neighbour scenario (active window beside, changing background); synthetic only as labelled extras.
- Subscriptions: controlled peer, then idle sample with it connected.
- No benchmark-only tricks (b33492c revert); quote the general case.
- Loaded machine: alternate old/new ≥ 8 times, compare minimums (8d6cf10).
- Never build or lint during a bench: 1-2 ms p99 spikes on a 5 µs row were preemption, gone on a quiet rerun (5120x1440 sealed copy p99 1657 -> 14 µs).
- Report cost vs target; a miss becomes a leftover with a profile hint.
- "Display path flat" rows time every place the side consumer's waits land; compose-ns misses lease reclaims in commit import (output share 0.2 -> 0.5 µs p50).
- compose-ns misses commit-time conversion; also time client commit to frame callback (HDR fallback mirror on pool, 5120x1440 frame 308 -> 67 ms).

## Keeping this file current

- Optimization slices add a rule for a new generic lesson, or tighten an existing one; same commit series.
- One rule, one line: what to do, then one evidence ref (`SHA before -> after unit`). No feature details, run lists or methodology; those go in commits and `benchmarks/`.
- Merge duplicates; remove or correct disproved rules, citing the commit.
