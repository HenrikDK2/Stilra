# Investigating RAM and GPU memory

[Branch stress](profiling.md#stress-a-branch) automatically saves `memory-diagnostics.md` and structured evidence. Sampled live heap callers exclude freed transients. Unresolved offsets can group callers.

## Read the evidence

| Question | Evidence |
| --- | --- |
| When did WM residency grow? | Phase boundary RSS, PSS, private/shared memory and signed changes. |
| Was memory displaced into swap? | SwapPss, page faults, host swap activity and pressure stall counters. |
| Which storage remained? | Owner checkpoints: textures, CPU buffers, effect caches, upload staging and profiler storage. |
| Which GPU memory grew? | `report.json` → `memory.drm`: total, shared, resident, active and purgeable [counters](https://docs.kernel.org/gpu/drm-usage-stats.html#memory) by reported region. |
| Did the final scene differ? | Surface identities, dimensions and mapping state beside retained sizes. |
| Did saving affect memory? | Readings before and after the WM dump, plus explicitly timed snapshot observations. |

`stress.phases.json` persists completed phases and boundary observations, including after later failures. `memory-stats-*.json` preserves bounded owner checkpoints independently of trace-ring loss. `memory-diagnostics.json` holds the interpreted comparison; `report.json` includes it under `memory.phase_diagnostics`.

## Compare carefully

Boundary observations run outside timed actions and expose their collection intervals, but still perturb the session. CPU deltas use process lifetime counters at kernel clock-tick resolution, including finished export threads. Compare matching instrumentation, workload, output, scale and final surface dimensions.

PSS measures proportional residency. Buffer capacity, logical image size, resident-page estimates and Vulkan allocations are different, overlapping measurements. Do not add them together or subtract them from PSS to infer an unexplained leak.

Sampled peaks can miss short phases. Missing readings, identity changes and counter resets stay unknown. Release requires complete owner sets.

`owners.current_surface_groups` groups observed endpoint bytes by category, basis and lazy state before ranking. Check coverage. Visibility remains unknown.

Rolling GPU samples aggregate process regions; explicit recordings preserve DRM-client identity. Shared references overlap; requested storage does not prove residency.

Host pressure does not prove WM-caused swapping. Post-dump change measures retained memory across saving, not peak temporary allocation or isolated profiler overhead.

Rebuild with one reporter: GPU memory peaks require residency counters; total-only captures retain unknown residency.
