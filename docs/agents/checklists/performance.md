# Performance

Claims require measured numbers ([measuring](../../development/measuring.md), [performance](../../development/performance.md), [stress loop](../../development/stress-loop.md)). Every item needs a test or recorded metric.

- **Zero steady-state allocations.** Count per thread (`--counters` / `CountingAlloc`) after warmup on hot compositor, panel, and input paths. *Test:* run N frames/events -> assert 0 unexpected allocations.
- **Worst, not average.** Judge p95/p99 frame time, lag, and max work count across N frames/events, not just mean.
- **Flat scaling.** Per-frame and per-event CPU, wakeups, and memory stay bounded as window/output counts grow (`scale-windows|outputs|hidpi|hdr`). *Test:* compare counts at small vs large sizes.
- **Lavapipe vs hardware.** Cloud Lavapipe GPU,VRAM, pacing, and latency numbers are `simulated` A/B evidence only; never claim physical GPU absolutes without an operator hardware capture.
- **Locks and copies.** No hot-path lock, redundant SHM/texture copy, or full damage repaint without a measured reason.
- **Opt switches.** Guard speculative optimizations with `stilra_sys::opt!`, verify with `just opt-verify`, and confirm before/after with `just bench CRATE --base origin/dev` (or `stress-batch` for whole-system changes).
- **Separate cold start.** Report first frame / startup separately from steady state.
- **Parallel timing.** Run changed tests twice in parallel under load (`bin/slowest`); list any >=1 s.

**Siblings:** list every other per-frame, per-commit, or per-event hot path checked.
