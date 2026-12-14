# Investigating RAM growth

Run the usual [branch stress command](profiling.md#stress-a-branch). Each new capture includes `memory-diagnostics.md` and structured evidence in the stress ZIP; no separate collection command is needed. Ordinary recordings also report memory around the profile dump.

## Read the evidence

| Question | Evidence |
| --- | --- |
| When did WM residency grow? | Phase boundary RSS, PSS, private/shared memory and signed changes. |
| Was memory displaced into swap? | SwapPss, page faults, host swap activity and pressure stall counters. |
| Which storage remained? | Owner checkpoints: textures, CPU buffers, effect caches, upload staging and profiler storage. |
| Did the final scene differ? | Surface identities, dimensions and mapping state beside retained sizes. |
| Did saving affect memory? | Readings before and after the WM dump, plus explicitly timed snapshot observations. |

`stress.phases.json` saves intervals and boundary observations after each completed phase, preserving them if a later phase fails. `memory-stats-*.json` preserves bounded owner checkpoints independently of trace-ring loss. `memory-diagnostics.json` holds the interpreted comparison; `report.json` includes it under `memory.phase_diagnostics`.

## Compare carefully

Boundary observations run outside each phase's timed action interval; their own intervals expose collection cost. They still perturb the session. CPU deltas use process lifetime counters at kernel clock-tick resolution, retaining CPU from finished export threads. Compare captures with the same instrumentation, workload, output size, scale and final surface dimensions.

PSS measures proportional residency. Buffer capacity, logical image size, resident-page estimates and Vulkan allocations have different meanings; their totals overlap. Do not add them together or subtract them from PSS to infer an unexplained leak.

Periodic peaks are observed samples, not continuous maxima. Short phases may contain none. Missing readings, process-identity changes, incomplete checkpoints and reset counters remain unavailable. A missing owner proves release only when both owner sets are complete.

Host pressure is context, not proof that the WM caused swapping. Post-dump change measures retained memory across saving; it does not measure peak temporary allocation or isolate profiler overhead from concurrent client activity. Older captures remain readable with unavailable new evidence.
