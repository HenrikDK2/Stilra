# Performance investigation — lookup only

Rules: [performance](performance.md). Report: [profiling](profiling.md), [diagnosis](diagnosis.md).

## Procedure
1. Fetch origin main; pin base SHA/renderer/profile/scenario. Isolated repeats, same machine.
2. Measure before reading code: `just bench-idle` (empty, scale2-shm-30hz, callback-loop, desktop), `just bench` (frames/damage %/full-output frames/PSS), smaps/strace/perf. `just bench-stress`: ~100 windows (Firefox, Files, foot, scale-2 fillers), 5120x1440 scale 1.15. Interactive rounds enable the panel and animations. Check cursor-only bursts, Super+W, Dashboard focus return and live preview hover separately from keyboard trials and mixed actions. Inspect `.target/stress/*/stress.md` and `report.md`: per-phase WM CPU/PSS, pointer hitches, frame misses and no-input recovery. Check simultaneous retiles across rapid layout and order reversals, completion gaps and return to rest. Compare workload and total elapsed separately, excluding builds. Verify alternating window/workspace focus coverage before send-to-focus comparison; headless lacks presentation feedback.
3. Assign RAM and CPU work every sweep, idle desktop services and WM first. Attribute peak/retained PSS after repeated actions; fix avoidable retention, report before/after memory/CPU/latency tradeoffs and gaps.
4. One stress baseline per sweep. Freeze a focused benchmark per bottleneck; iterate in isolation until gains stall. Apply [research and retry](performance.md#workflow).
5. After all bottlenecks, rerun stress; verify combined changes: `just lint`, crate tests, windows/hdr_identity/hdr_cursor journeys, `just journey profile-gpu`, `just bench-idle`. New profile starts next sweep.
6. Each finding: evidence, fix/no fix and why (below threshold/not WM cost), hardware gaps.

## Attribution
| Question | Evidence |
| --- | --- |
| Mapping PSS | /proc/PID/smaps by mapping before/after: client pool, driver, arena, stilra:pixels |
| wm heap | heaptrack live total by hand; below smaps growth implies arena retention/driver threads |
| Resident gauge | named mapping RSS, not created size |
| Syscalls/turn | strace -c / turns; per-turn/row growth |
| Thread CPU | perf self-time share of thread AND core |

## Known artefacts
- Fresh base; leaked peers skew PSS, parallel runs skew timing. One journey/bench at a time.
- Lavapipe textures use host RAM; first-use LLVM text/thread arenas add ~5.7/4 MiB. Gate named classes, not an unreachable <11 MiB whole-PSS delta.
- Separate profiler rings/dump snapshots from growth. VM wakes noisy (scale2-shm-30hz ±19 wakes/s); pair base/candidate, not just threshold.

## What did not work
No gate-free fixes, acceptance before attribution or unverifiable hardware changes. Real KMS/GPU/cursor: evidence + hardware check; preserve behavior unless provable. <1% core or <1 MiB is low priority, not forbidden; fix cumulative/hot-path costs when justified. Report tradeoffs.

## Not verified on hardware
Pool release, dumb-buffer residency and lavapipe bench-fast CPU figures need owner profile.
