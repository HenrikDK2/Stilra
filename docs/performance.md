# Performance

Read before designing a feature on input, commit, render, effects, wallpaper, panel, decode or event paths. Base rules: [phase1 Performance rules](phase1.md#performance-rules). Pool: [ADR 0002](decisions/0002-pixel-worker-threads.md). Renderer direction: [ADR 0003](decisions/0003-zero-copy-and-gpu-renderer.md). Bench: [benchmarks/README](benchmarks/README.md). Overfit audit: [research/2026-12-04-bench-overfit-audit](research/2026-12-04-bench-overfit-audit.md). [code-style.md](code-style.md) still applies: get speed from algorithm, data layout and skipped work, never from denser code.

## Design checklist (before code, answer in report)

- Data flow: source -> each copy/convert -> destination. Count output-sized copies; target one.
- One owner and one source of truth per datum; no hand-synced second representation (ed5d6b6).
- Per frame/event: what changes, what stays. Unchanged inputs cost a lookup, not a rebuild.
- Budget: frame 8.33 ms at 5120x1440 (ADR 0002); state the op's share in us at 1080p and 5120x1440.
- Cull: how the new layer/node skips work under opaque content and outside damage.
- Memory: peak and retained bytes; when each buffer is freed.
- Wakeups: idle 0; name the readiness fd or deadline behind each wake.
- GPU/dmabuf (ADR 0003) planned: keep CPU path interface buffer-agnostic.

## Rendering

- Subtract opaque regions from damage and paint lists before clear/blend (a35617a 9.95 -> 1.85 ms/frame; 8e2eaa0).
- Damage changed pixels only; move/resize damage old+new exposed bounds (d5e9bcf resize 170 -> 10 us).
- Unchanged content sends no damage (65b8155 45 -> 0 requests/slide).
- Focus/hover state stays out of cache keys and expensive damage (279a406).
- Cache derived pixels keyed on every input, not geometry alone (378c07e 1305 -> 1.7 us).
- Write into the final destination (shm mapping, scanout, shadow); no staging buffer + full copy; update partial strips in place (5396d0d client CPU 19.8 -> 5.7 ms/frame; 55960aa, caf8eaf).
- Uniform-run fast paths need a min run length and ~0 cost on dense content (24d8186 64 px; 2b2c9e3).

## Memory

- Allocate scratch once at max size; reuse across frames and row bands (87b775a).
- Bulk copy destination aligned like the source (4d0bdd4 29 MiB copy 10.11 vs 1.70 ms; 879f4cc unaligned p99 13.1 -> 16.3 ms).
- Caches bounded; report retained bytes (33b57b7 31.5 -> 4.0 MB).
- Free decoded/mapped pixels when last consumer finishes (44933b5 PSS 29 -> 0.8 MiB).
- Prepare large data just before its deadline; no preload (a5e8134 PSS 57 -> 1 MiB).
- Compact uniform rows; no eager full-size buffers (a662585 PSS 73 -> 47 MiB).
- Size LUTs by measured bytes and cache fit (d0ef9dd dropped 64 MiB cube; 3cb3c97 172 -> 30 KB).
- Decoders stream rows; no whole-image intermediates (f523004, bd76d0c).

## Event loop and I/O

- Existing epoll readiness only; async completion via fd; no polling timers, no blocking wait on main thread.
- Timers: absolute deadlines on fixed monotonic grid; arm only when work pending (f8ad845, 7c2dd2d).
- Skip redundant syscalls: same timerfd value, empty flush (c62e835, f512228).
- Watchdogs disarm when idle (ee9748c).
- Product timeouts honour `WM_TEST_TIME_SCALE` from first commit (07f7484 retrofit, 9 files).
- Reconcile only changed objects per event (73074b9).
- One syscall per bulk copy; batch writes (84e343b).
- Accumulate split reads (ccff6cd); reuse receive scratch across wakes (4551290).
- Cross-socket ordering explicit (7e242ac).
- Build indexes/match tables at config load; keep across unchanged reloads (d361c64, 10ecadd).

## CPU kernels

- Choose algorithm complexity first: sorted edges + live list, row reuse (2aa4c4a 228 -> 58 us). Naive per-row edge walk in 85c7c71 needed a follow-up fix series.
- Output-sized per-frame kernel over its share: AVX2 + scalar tail, identical output, in first version (1820b42 16.6 -> 1.35 ms).
- Search wm-sys/color for an existing kernel before writing one; wire it (5375da2).
- Precompute per row/span/table, not per pixel per frame (2b2c9e3, c2a1bc3).
- Pool only when single-thread SIMD misses budget by measurement; min 16384 px/job (f15899e).
- No per-paint thread spawns; use the wm-sys pool (027db3a -> 5f336cf).

## Measure inside the feature slice

- New kernel/path: timing (example or bench) + frame-dump/reference check for identical output.
- Bench row in the same slice, not later (3f87bff, aca6e7f came after features): scenario or `scripts/bench-ab`, 1080p and 5120x1440: p50/p99, CPU/frame, PSS, idle wakeups, retained bytes.
- Realistic content (`WM_BENCH_CONTENT` text/ui/photo, photo wallpaper, partial damage); flat/synthetic results labelled extra, never the justification.
- No bench-only fast paths; each trick names the real workload it serves and costs ~0 on miss (b33492c revert).
- Quote general case, not best case (c2a1bc3 is flat-only).
- Report per-op cost vs stated target; miss = leftover with profile hint.
