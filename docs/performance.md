# Performance

Read before hot-path work. See [benchmark commands, slots and scenarios](benchmarks/README.md).

## Architecture

- One thread and epoll loop for events, protocol, state and input. Zero idle wakes.
- Batch composition damage. Separate scene and target catch-up damage. Pace callbacks by monotonic grid (`--refresh`, default 120) or nested host callbacks.
- Directly present client buffers when geometry, overlays, effects and color allow. Hold until replacement and release, then repaint fully.
- Keep composed pixels for next frame. Restore borrowed pixels before reuse.
- Key and commit paths: no blocking I/O, allocation or logging after startup (protocol arrays, resized shadows, `fork`/`exec` excepted).
- Tracing costs one branch when disabled.
- Thread only full-frame kernels that miss single-thread budget. Fixed `stilra-sys` pool, row splits, futex idle. Disable with `--render-threads 1`.
- Use `stilra-sys` Vulkan FFI. Software is pixel reference, fallback and test default. KMS auto selects Vulkan after successful init.

## Hot-path checklist (answer in report)

- Data path: source, copies, conversions, destination. Aim for one copy into final storage.
- Ownership: one owner and source of truth per datum; storage-independent APIs.
- Change rate: unchanged input costs a lookup and emits nothing.
- Budget: µs at 1080p and 5120×1440 against 8.33 ms.
- Memory: peak and retained bytes, owner, release point.
- Wakeups: zero idle; every wake has an fd or deadline.

## Rules

- Work only on visible damage and skip unchanged inputs. Pan retained opaque content or repaint exposed bands when cropping is unavailable.
- Skip interactive resize relayout when requested client size changes but committed scene stays fixed.
- Try known fast paths first. Check per frame and fall back on mismatch. Set thresholds so misses cost nothing.
- Stream source rows and chunks into final storage. Batch syscalls and barriers. Keep data on the consuming device. Never CPU-read GPU memory.
- Borrow decoded fields. Reuse scratch, buffers, pools, kernels and parsed data. Key caches on relevant inputs and versions. Cache misses. Bound entries and bytes.
- Invalidate nested caches only where per-source damage affects pixels.
- Reuse filter intermediates across footprints.
- Reuse screenshot pixels. Compare PNG effort, publication latency and bytes.
- Load optional resources with a fallback, one per idle turn. Prewarm costly static results off-thread.
- Keep latency threads nonblocking. Use revocable leases. Validate on readiness without retries.
- Free after last use or an idle deadline. Return pages. Retain only what output cannot regenerate.
- Scope protocol lifetimes to their owning resource. Release queued callbacks on destruction.
- Cache repeated raster rows once when regeneration needs no extra pixel pass.
- Wake less: arm absolute-grid deadlines only for pending work; skip redundant syscalls and empty flushes; pace refused work by deadline, not completion.
- Cut complexity, hoist invariants, specialize common exact cases, skip identity filters and use bulk contiguous copies, fills and SIMD. Preserve tap order, tails, rounding and output.

## Measuring honestly

- Bench hot-path changes. Verify paths and pixels on realistic content, including neighbours and scroll modes at each size. Repeat mismatched baseline captures.
- At both sizes report p50/p99, CPU, GPU time, PSS, idle wakes and binary size against targets. Profile misses.
- After builds, alternate old/new for at least 8 pairs on a fixed base. Rerun flagged rows alone.
- Split input, client, compose, fence and flip latency. Separate cold, warm, deferred and dispatch work. Timestamp receivers on one clock.
- Time startup through the first usable frame with fresh or primed private caches.
- Separate CPU submission, GPU execution and presentation on the same worst frame.
- Attribute missed flips to commit, readiness or scanout, and gate repaint lead on SHM and explicit-sync DMA-BUF key-to-flip, cadence and settled idle wakes.
- Use real GPU acquire fences. Match feedback, animation cadence, and cursor-plane changes to display-clock flips.
- Sample per-process idle memory, CPU and wakes after the desktop parks; honor test time scaling from the first commit.
- Percentiles use nearest rank; any lost sample fails the run.
- Score CPU per event. Count shared workload samples once.
- Proxies exclude input hardware, scanout and panel. PSS splits shared pages. Context switches approximate wakes. Verify baseline ISA (SSE2) for SIMD wins.

## Workflow

- Feature slices run hot-path smoke rows only and answer checklist.
- Optimize after feature commit on a fixed SHA. Remeasure after rebase only when measured paths change. Commit wins with numbers. Report rejects.
- Stop single-topic areas below 5% summed gains (latency, CPU, RAM, GPU, wakes). Exclude size. +16 KB per slice is pre-approved with a clean gate.
- Rank cross-cutting areas like startup by component cost. Below 5% per round, advance to the next component. Close after testing every major cost.
- Tests use optimized builds with dev assertions. Start release builds first, run independent gates concurrently and keep builds off timed cores.
- Reuse a clean main pass when repository inputs, artifacts, environment and CPU affinity match.
- Queue timed flows on overlapping cores. Overlap protocol waits in independent sessions. Run pacing and dedicated GPU measurements alone.
- Exclude optional startup instrumentation and unused interpreter site initialization from default startup.
- Compare resolved Cargo features before merging build commands; feature unification can remove checked variants.

## Keeping this file current

- Generic rules only, one line each, no source names. Numbers go in commits, benchmarks or roadmap.
- Fold lessons into existing rules. Cite commits when correcting disproved rules.
- Measured commits give units and update a rule or carry a `Perf-doc:` reason.
