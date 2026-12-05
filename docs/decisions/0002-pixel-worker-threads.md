# 0002: Worker threads for full-frame pixel kernels

2026-12-04, accepted (lead).

## Decision

- Event loop, protocol, state and input stay on one thread.
- Full-frame pixel kernels (color conversion, blur, large blends) may split rows across a fixed pool of worker threads owned by `stilra-sys`, only when single-thread SIMD misses the 8.33 ms frame budget at 5120x1440 by measurement.
- Pool size fixed at startup (default: min(8, logical CPUs / 2)); `--render-threads 1` disables it. Quiet 5120x1440 dense HDR conversion: 41.8 ms at 1 thread, 10.6 at 4, 5.6 at 8; CPU per frame unchanged (41.6-43.7 ms).
- Workers block on a futex while idle: zero idle wakeups. Main thread hands out row ranges and waits; no shared mutable state outside the frame's buffers.
- Damage below a size threshold stays on the main thread.

## Why

Measured 5120x1440 dense SDR-to-PQ conversion: 14.6 ms single thread with AVX2, against an 8.33 ms budget. GPU (allowed by roadmap Phase 4 decisions) costs FFI and driver surface; threads fix the budget with less code.

## Consequences

- Pool unsafe and sync primitives live in `libs/platform/sys`.
- Benchmarks report CPU time as well as latency; thread use must not raise idle CPU or wakeups.
