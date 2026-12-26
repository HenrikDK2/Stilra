# Stilra performance evidence

Use the [measurement guide](../../development/measuring.md), [performance methodology](../../development/performance.md) and [stress loop](../../development/stress-loop.md) for the base performance checklist.

- Count allocations per thread after warmup with `--counters` or `CountingAlloc`. Expect zero unexpected allocations on hot compositor, panel and input paths.
- Compare small and large workloads with `scale-windows`, `scale-outputs`, `scale-hidpi` and `scale-hdr`. Record frame tails, lag and maximum work. Check SHM and texture copies and full damage repaints.
- Label cloud Lavapipe measurements of GPU work, VRAM, pacing and latency as simulated. Require hardware captures for physical GPU claims.
- Guard speculative optimizations with `stilra_sys::opt!`. Have the runner verify `just opt-verify` and compare `just bench CRATE --base origin/dev` or `stress-batch` for whole-system changes.
- Apply the stricter [project timing gate](../../development/agent-tools.md) through `just slowest`.
