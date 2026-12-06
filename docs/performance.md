# Performance

Read before hot-path work. Find commands, slots and scenarios in [benchmarks](benchmarks/README.md).

## Architecture

- One thread and one epoll loop for events, protocol, state and input. Zero idle wakeups.
- Compose damage together. Separate scene and per-target catch-up damage. Pace callbacks on a fixed monotonic grid (`--refresh`, default 120) or nested host callbacks.
- Present client buffers directly when geometry, overlays, effects and color allow. Hold until replaced and released, then repaint fully.
- Keep composed pixels in next-frame storage; restore borrowed pixels before reuse.
- Key and commit paths: no blocking I/O, allocation or logging after startup (protocol arrays, resized shadows, `fork`/`exec` excepted).
- Tracing costs one branch when disabled.
- Use threads only for full-frame pixel kernels that miss single-threaded budget. Fixed `stilra-sys` pool, row splits, futex idle. Disable with `--render-threads 1`.
- Vulkan via in-house `stilra-sys` FFI. Software is pixel reference, fallback and test default. KMS auto selects Vulkan if initialization succeeds.

## Hot-path checklist (answer in report)

- Data path: source, copies, conversions, destination; aim for one copy into final storage.
- Ownership: one owner and source of truth per datum; storage-independent APIs.
- Change rate: unchanged input costs a lookup and emits nothing.
- Budget: µs at 1080p and 5120×1440 against 8.33 ms.
- Memory: peak and retained bytes, owner, release point.
- Wakeups: zero idle; every wake has an fd or deadline.

## Rules

- Work only on visible damage and skip unchanged inputs. Pan retained opaque content or repaint exposed bands when cropping is unavailable.
- Skip interactive resize relayout when requested client size changes but committed scene stays fixed.
- Try known fast-path candidates before discovery. Check every condition per frame, fall back on mismatch and set thresholds so misses cost nothing.
- Write into final storage, stream chunks and batch syscalls and barriers. Keep data on the consuming device. Never CPU-read GPU memory.
- Borrow decoded fields. Reuse scratch, buffers, pools, kernels and parsed data. Key caches on relevant inputs and versions. Cache misses. Bound entries and bytes.
- Track damage bounds per source in nested caches so changes to one input invalidate only the pixels that depend on it.
- Load optional resources lazily behind a fallback, one per idle turn. Prewarm costly static results off-thread.
- Keep the latency thread nonblocking. Offload under revocable leases and validate on readiness without retries.
- Free after last use or an idle deadline. Return pages. Retain only what output cannot regenerate.
- Cache repeated raster rows once when regeneration needs no extra pixel pass.
- Wake less: arm absolute-grid deadlines only for pending work; skip redundant syscalls and empty flushes; pace refused work by deadline, not completion.
- Cut complexity, hoist invariants, skip identity filters and use contiguous bulk copies, fills and SIMD. Preserve exact tails, rounding and output.

## Measuring honestly

- Ship a bench row per hot-path change. Verify the path taken and identical output on realistic content and neighbours. Compare repeated baseline captures when pixels differ.
- Report p50/p99, CPU, GPU time, PSS, idle wakes and binary size against targets at both resolutions. Give profile hints for misses.
- After builds, alternate old/new for at least 8 pairs on a fixed base. Rerun flagged rows alone.
- Split latency into stages (input, client, compose, fence, flip), cold from warm, and deferred work from dispatch; use one clock across renderers and timestamp delivery at the receiver.
- Time stages of the same worst frame. Separate CPU submission, asynchronous GPU execution and presentation.
- Attribute missed flips to commit, readiness or scanout, and gate repaint lead on SHM and explicit-sync DMA-BUF key-to-flip, cadence and settled idle wakes.
- Use real GPU acquire fences. Match presentation feedback to display-clock flips.
- Sample idle only after the compositor parks; honor test time scaling from the first commit.
- Percentiles use nearest rank; any lost sample fails the run.
- Count CPU per event in the CPU category. Count shared workload resource samples once.
- Know the limits: proxies exclude input hardware, scanout and panel; PSS splits shared pages; context switches approximate wakeups; check baseline ISA (SSE2) before trusting SIMD wins.

## Workflow

- Feature slices run hot-path smoke rows only and answer the checklist.
- Optimize after feature commit with a fresh agent and fixed base SHA. Remeasure after rebase only if measured paths changed. Commit wins with numbers. Report rejected trials.
- Stop an area when a round's summed gains (latency, CPU, RAM, GPU, wakes) stay under 5%; binary size never counts; growth up to +16 KB per slice is pre-approved when the gate is clean.
- Tests: use optimized builds with dev assertions; start release compilation first, run independent gate stages concurrently, and keep compilation off cores running timed flows.
- Reuse a clean main pass when repository inputs, artifacts, environment and CPU affinity match.
- Queue flow suites on overlapping physical cores before timing. Overlap protocol waits in independent sessions and keep pacing and dedicated GPU measurements alone.
- Exclude optional startup instrumentation and unused interpreter site initialization from default startup.
- Compare resolved Cargo features before merging build commands; feature unification can remove checked variants.

## Keeping this file current

- Generic rules only, one line each, no source names; numbers go in commits, benchmarks or roadmap.
- Fold lessons into existing rules first. Cite the commit when correcting a disproved rule.
- Measured commits give units and update a rule or carry a `Perf-doc:` reason.
