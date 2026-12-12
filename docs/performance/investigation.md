# Performance investigation — lookup only

Rules: [performance](performance.md). Report fields: [profiling](profiling.md), [diagnosis](diagnosis.md).

## Procedure
1. Fetch origin main; pin base SHA/renderer/profile/scenario. Isolated repeats, same machine.
2. Measure before reading code: `just bench-idle` (empty, scale2-shm-30hz, callback-loop, desktop), `just bench` (frames/damage %/full-output frames/PSS), smaps/strace/perf. `just bench-stress`: ~100 windows (Firefox, Files, foot, scale-2 fillers), 5120x1440 scale 1.15, focus/reorder/send/toggle; inspect `.target/stress/*/stress.md` beside `report.md` for per-phase WM CPU/PSS, pointer hitches, frame misses and no-input recovery. Check alternating window and workspace focus coverage before comparing send-to-focus latency. Headless frames lack presentation feedback.
3. Assign both RAM and CPU work in every sweep, starting with idle desktop services and the WM. Trace peak and retained PSS after repeated actions to their owners. Fix avoidable retention and report before/after memory, CPU and latency tradeoffs. Flag missing measurements.
4. Reuse one stress baseline per sweep. For each desktop bottleneck, freeze a focused benchmark and iterate in isolation until gains stop repeating. Apply the [research and retry rule](performance.md#workflow) before moving on.
5. After covering all desktop bottlenecks, rerun stress and verify the combined changes (`just lint`, crate tests, windows/hdr_identity/hdr_cursor journeys, `just journey profile-gpu`, `just bench-idle`). Use the new profile for the next sweep.
6. Each finding: evidence, fix/no fix and why, below threshold/not wm cost, hardware gaps.

## Attribution
| Question | Evidence |
| --- | --- |
| Mapping PSS | /proc/PID/smaps by mapping before/after: client pool, driver, arena, stilra:pixels |
| wm heap | heaptrack live total by hand; below smaps growth implies arena retention/driver threads |
| Resident gauge | compare named mapping RSS; created size is not resident bytes |
| Syscalls/turn | strace -c divided by turns; look for per-turn/row growth |
| Thread CPU | perf self-time share of thread AND core |

## Known artefacts
- Fresh base; leaked peers skew PSS, parallel runs skew timing. One journey/bench at a time.
- Lavapipe texture memory is host RAM; first-use LLVM text/thread arenas add ~5.7/4 MiB. Gate named classes, not an unreachable <11 MiB whole-PSS delta.
- Separate profiler rings/dump snapshots from growth. VM wake limits can be noisy (scale2-shm-30hz varied ±19 wakes/s); compare paired base/candidate, not just threshold.

## What did not work
No gate-free fixes, acceptance before attribution or unverifiable hardware changes. Real KMS/GPU/cursor: evidence + hardware check; preserve behavior unless provable. Costs <1% core or <1 MiB are low priority, not forbidden; fix when cumulative or hot-path gains justify it. Report evidence/tradeoffs.

## Not verified on hardware
Pool release, dumb-buffer residency and CPU figures from lavapipe bench-fast need an owner profile.
