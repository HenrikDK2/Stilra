# Known limitations

The project separates intended [behavior](../behavior/behavior.md) from implementation gaps. The observations below were recorded around `b789e155f`, `303c0d169` and `c0d06c3a`; historical repair-branch passes do not establish the state of current main.

## Elapsed spans and CPU attribution

At `0fd8e7f`, the profiler still derives CPU-labelled stage values from elapsed spans minus nested spans. Blocking and descheduling remain included; scheduler CPU attribution is unresolved. [Current formulas](profiler-diagnosis.md#time-attribution).

The headless Firefox focus capture `20261213T010006Z-l0m6xttm` reported composition at 53% of a core versus 31.63% for the whole WM. One crossing accumulated 822 ms of submit spans while all WM threads consumed about 550 ms. These values demonstrate the attribution mismatch, not additional CPU work.

## Recorded measurement gaps

| Area | Observation and limit |
| --- | --- |
| Thread exits | Benchmark CPU totals sum live threads. Exited threads and unreadable counters can disappear from a phase delta. |
| Memory capacity | A 100-window bench-fast stress run in a 16 GiB cgroup logged 12 OOM kills and produced no final stress report. A scale-2 terminal resize on a 5120×1440, scale-1.15 output matched disk-backed/resident slot hashes; atlas size grew from 23,577,600 to 94,310,400 bytes. This does not establish full-workload capacity. |
| GPU timestamps | All 325 frames in the Firefox capture had `gpu_done_ns < gpu_submit_ns`; frame 119 recorded 2472847158180 and 2472864121639 ns. The exporter timestamps submit return, so software GPU work can finish earlier. Their difference is not GPU elapsed time. |
| Visible latency | The same capture confirmed 32 crossings and 32 control motions, but all 64 pointer dispatches had zero source nanoseconds in `arg3`; `arg0` has millisecond precision. Transient send times produced P50/P99, but saved traces lack exact per-input timing and all 325 presentation timestamps. |
| Mixed workload | 11 planned windows and 45 fillers had unconfirmed startup placement; only 3 of 50 animation intervals overlapped. Four Files reports lacked CPU samples. |
| RAM changes | Shape-mask budgets, JPEG lifetimes and deleted Files metadata had native regression coverage; complete desktop RAM/PSS and frame-pacing results were absent. Local NETLINK_ROUTE isolation failed. Sparse public Files IDs use binary search after compaction; bulk sorting retains direct indexes. |
| Software/VM effects | Earlier notes without run identifiers recorded ~5.7 MiB first-use LLVM text, ~4 MiB thread arenas and ±19 wakes/s variation for `scale2-shm-30hz`. Pool release, dumb-buffer residency and lavapipe bench-fast CPU figures were marked unverified on hardware. |

## Recorded behavior gaps

| Area | Observation and limit |
| --- | --- |
| Focus duration | The [context indicator](../behavior/behavior-windowing.md#focus-indicator) specifies about 0.9 s. The recorded implementation held for 1.6 s; its final 480-pixel fade burst began at 1.587 s. |
| Focus handle | 113 recorded 480-pixel settle clips painted Firefox parent 8 then fully opaque child 5 (scene flags 3). The handle is drawn in the parent pass; child occlusion is possible but was not visually established. |
| Cursor alpha | Per-damage clipping can draw overlapping translucent cursor sprites. The mixed diagnostic had 45 over-canvas action frames; a visible blending error was not established. |
| Task Manager tooltip | Moving across columns within an unchanged grouped row can leave the summed-RSS note missing or stale until another repaint. |
| Sparkline gaps | At `303c0d169`, clamping before nonfinite filtering turned infinite observations into valid high/low readings instead of gaps. |

[Hardware coverage](../testing/hardware-test.md) describes the separate physical GPU/KMS/HDR/scanout limits.
