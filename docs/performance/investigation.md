# Performance investigation — lookup only

Rules: [performance](performance.md). Report fields: [profiling](profiling.md), [diagnosis](diagnosis.md).

## Procedure
1. Fetch origin main; pin base SHA, renderer, profile, scenario; compare isolated repeat runs on same machine.
2. Measure before reading code: `just bench-idle` (empty, scale2-shm-30hz, callback-loop, desktop), `just bench` (frames/damage %/full-output frames/PSS), smaps/strace/perf. `just bench-stress`: ~100 windows (Firefox, Files, foot, scale-2 fillers), 5120x1440 scale 1.15, focus/reorder/send/toggle; per-phase time, CPU, roundtrip p50/p95/max, >50 ms hitches; report in `.target/stress`.
3. Attribute cost before fixing; research primary docs and comparable pinned implementations; record URLs/rejected alternatives.
4. Freeze failing base gate, fix, rerun identical gate; report wakes/faults/latency tradeoffs.
5. Regression checks: `just lint`, crate tests, journeys windows/hdr_identity/hdr_cursor (nextest), `just journey profile-gpu`, `just bench-idle`.
6. Per finding: evidence, fixed/not fixed and why, below threshold/not wm cost, hardware gaps.

## Attribution
| Question | Evidence |
| --- | --- |
| Mapping PSS | /proc/PID/smaps by mapping before/after: client pool, driver, arena, stilra:pixels |
| wm heap | heaptrack live total by hand; below smaps growth implies arena retention/driver threads |
| Resident gauge | compare named mapping RSS; created size is not resident bytes |
| Syscalls/turn | strace -c divided by turns; look for per-turn/row growth |
| Thread CPU | perf self-time share of thread AND core |

## Known artefacts
- Pin fresh base; leaked peers distort PSS, parallel runs distort timing. One journey/bench at a time.
- Lavapipe texture memory is host RAM; first-use LLVM text/thread arenas add ~5.7/4 MiB. Gate named classes, not an unreachable <11 MiB whole-PSS delta.
- Separate profiler rings/dump snapshots from growth. VM wake limits can be noisy (scale2-shm-30hz varied ±19 wakes/s); compare paired base/candidate, not only threshold.

## What did not work
No failing gate, acceptance before attribution, or unverifiable hardware changes. For real KMS/GPU/cursor paths add evidence and state hardware check; leave behavior unless provable. List costs <1% core or <1 MiB with numbers rather than fix.

## Not verified on hardware
Pool release, dumb-buffer residency and CPU figures from lavapipe bench-fast need an owner profile.
