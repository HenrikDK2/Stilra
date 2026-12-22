# Measuring

How to measure speed so a loaded machine cannot excuse a result. Use `bin/measure` for isolated timing runs, `just bench --counters` for crate counters, and `just stress` / `just stress-batch` for desktop workloads ([performance](performance.md), [stress loop](stress-loop.md)).

## Rules

- The worst case counts, not the average: measure the largest input and the slowest path (p95/p99 frame time, lag, peak allocations).
- Gate tests avoid raw wall-clock assertions. Prefer thread CPU time, voluntary context switches, allocation counts (`CountingAlloc`), and work-count scaling.
- "It's the machine" is accepted only with deterministic counters (thread CPU or user instructions via `perf stat`) plus a scaling test that passes.
- Briefs and reviews state pass marks as numbers (e.g., max CPU time, 0 allocations, bounded work across 10 vs 60 windows), never "fast".
- Cloud Lavapipe GPU, VRAM, pacing, and latency numbers are `simulated` A/B evidence only; hardware absolutes require an owner capture.
- Never read single stress runs: three identical full ones differed by 25% in compositor PSS and 12% in CPU.
- Wall-clock reports go through `bin/measure` and state the cores and load it printed.

## Crate benchmarks & counters

- `just bench CRATE [FILTER] --counters` compares `origin/dev` with the working tree and checks allocations, bytes, peak bytes (`CountingAlloc`), context switches, and syscalls.
- `just compile-bench --base REF --head REF [--prefixes]` measures `stilra-wm` rebuild cost by default in warm lanes (`sccache` off) using user instructions (`perf stat`), falling back to wall time.
- Microbenchmarks isolate base and head checkouts by role and exact reference. Cached executables are reused only while their SHA-256 digests match.

## Panel drawer memory and damage

Run `bin/run cargo test -p stilra-panel --bin stilra-panel screen::rail::tests:: -- --nocapture`.
Compare pixel capacity and mask bytes when the narrow rail returns after focus loss or an animated close.
A drawer reopened before resize should reuse its buffer. Measure process PSS separately.

For mixed rail hover and drawer motion, run the same command with `screen::rail::glass_tests::`. Compare buffer damage bytes with full uploads and check shadow edges at fractional scales. A full frost paint can publish smaller changes. Resize and theme changes still invalidate the whole surface.

## bin/measure

`bin/measure CMD...` takes an exclusive lock (one timing run at a time across agents) and pins `CMD` to four cores (the last four, or `MEASURE_CORES`). It prints the cores and load.
