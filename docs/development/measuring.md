# Measuring

Measure speed so a loaded machine cannot excuse a result. Time with `just measure`, count with [crate benchmarks](performance.md#crate-benchmarks), test desktop workloads with `just stress` / `just stress-batch` ([stress loop](stress-loop.md)).

## Rules

- The worst case counts, not the average: measure the largest input and the slowest path (p95/p99 frame time, lag, peak allocations).
- Gate tests avoid raw wall-clock assertions. Prefer thread CPU time, voluntary context switches, allocation counts (`CountingAlloc`) and work-count scaling.
- "It's the machine" is accepted only with deterministic counters (thread CPU or user instructions via `perf stat`) plus a scaling test that passes.
- Briefs and reviews state pass marks as numbers (max CPU time, 0 allocations, bounded work across 10 vs 60 windows), never "fast".
- Cloud Lavapipe GPU, VRAM, pacing and latency numbers are `simulated` A/B evidence only; hardware absolutes require an owner capture.
- Never read single stress runs: three identical full ones differed by 25% in compositor PSS and 12% in CPU.
- Wall-clock reports go through `just measure` and state the cores and load it printed.

## Tools

- `just measure CMD...` takes an exclusive lock (one timing run at a time across agents) and pins `CMD` to four cores (the last four allowed by CPU affinity, or `MEASURE_CORES`). It prints the cores and load.
- `just compile-bench --base REF --head REF [--prefixes]` measures `stilra-wm` rebuild cost by default in warm lanes (`sccache` off), using user instructions (`perf stat`) or wall time.
- Compile comparisons require each `--touch` crate in the selected build's dependency closure. Compile and microbench commands hold their lanes through measurement. Microbench cache entries include compiler settings and the head's overlaid sources, and executable digests must match.
- [Startup](startup.md) keeps client CPU and compositor CPU in separate series. CPU is sampled when the bench observes the applied commit. Missing readings keep their position in JSON as `null`.
