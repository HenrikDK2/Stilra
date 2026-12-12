# Performance investigation — lookup only

Rules: [performance](performance.md). Report fields: [profiling](profiling.md), [diagnosis](diagnosis.md).

## Procedure
1. Fetch origin main; pin base SHA/renderer/profile/scenario. Isolated repeats, same machine.
2. Measure before reading code: `just bench-idle` (empty, scale2-shm-30hz, callback-loop, desktop), `just bench` (frames/damage %/full-output frames/PSS), smaps/strace/perf. `just bench-stress`: ~100 windows (Firefox, Files, foot, scale-2 fillers), 5120x1440 scale 1.15, focus/reorder/send/toggle; per-phase time, CPU, roundtrip p50/p95/max, >50 ms hitches; .target/stress.
3. Attribute cost; research primary docs/pinned peers for novel/risky/uncertain design. Record URLs/rejected options.
4. Freeze failing base gate, fix, rerun identical gate; report wakes/faults/latency tradeoffs.
5. Regression checks: just lint, crate tests, journeys windows/hdr_identity/hdr_cursor (nextest), just journey profile-gpu, just bench-idle.
6. Each finding: evidence, fix/no fix and why, below threshold/not wm cost, hardware gaps.

## Attribution
| Question | Evidence |
| --- | --- |
| Mapping PSS | /proc/PID/smaps per mapping: client pool, driver, arena, stilra:pixels |
| wm heap | heaptrack live total by hand; less than smaps growth suggests arena retention/driver threads |
| Resident gauge | named mapping RSS, not created size |
| Syscalls/turn | strace -c / turns; per-turn/row growth |
| Thread CPU | perf self-time share of thread AND core |

## Known artefacts
- Fresh base; leaked peers skew PSS, parallel runs skew timing. One journey/bench at a time.
- Lavapipe textures use host RAM; first-use LLVM text/thread arenas ~5.7/4 MiB. Gate named classes, not unreachable <11 MiB whole-PSS delta.
- Separate profiler rings/dump snapshots from growth. VM wake limits noisy (scale2-shm-30hz ±19 wakes/s); compare paired base/candidate.

## What did not work
No gate-free fixes, acceptance before attribution or unverifiable hardware changes. Real KMS/GPU/cursor needs evidence + hardware check; preserve behavior unless provable. <1% core/<1 MiB low priority, not forbidden (cumulative/hot-path gains). Report tradeoffs/evidence.

## Not verified on hardware
Pool release, dumb-buffer residency, lavapipe bench-fast CPU figures need owner profile.
