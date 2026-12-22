# Profiling

Record what the desktop spends. Use `stilra-profile` for performance and [`stilra report`](../usage/troubleshooting.md) for diagnostics.

## Record

- `stilra-profile start` and `stop`; `--perf` adds stacks. Recordings time the GPU.
- **Mod+Shift+F12** records until pressed again, then saves.
- `STILRA_PROFILE=1` saves ongoing ones (the resource sampler parks on idle).

[Capture details](profile-capture.md): workload, heap sites, symbols, full data.

## Stress a branch

```sh
just stress main
just stress HEAD --runs 1 -- --rounds 1
```

Bare names fetch `origin`. The default is three release runs under Nix with lavapipe; evidence and ZIP land in `.target/stress/` and a failure stops repetition. Builds cache in `.target/stilra-stress-build` (2 refs; `STILRA_STRESS_CACHE=0` bypasses).

- `--workloads FILE` takes JSON argument arrays, e.g. `[["--rounds","0"],["--hidden-workspace"]]`; `--runs` repeats each (batch schema 2, ordinary 1; conflicts with `--` arguments). Failures record `failure_kind` and keep `wm-log.txt`.
- `just stress-baseline origin/dev` stores `.target/stress-baseline/<sha>/metrics.json` once per SHA (`STILRA_STRESS_BASELINE_DIR` moves it). `just stress HEAD --against-baseline` compares with the same arguments and profile into `against-baseline.md`. Cloud sessions start empty: run the baseline once.
- `STILRA_PROFILE_DIAGNOSTICS=1` logs finalization stages and CPU to stderr.

For one function or crate use [`just bench`](performance.md#crate-benchmarks); for hidden windows, [retention](hidden-workspaces.md).

## Results

Captures are in `${XDG_STATE_HOME:-~/.local/state}/stilra/profiles/`; rebuild with `stilra-profile report DIR_OR_ZIP`. Unfinished `report-stage.json` stages are inconclusive. To read them: [stacks](../reference/profiler-rules.md#reading-incomplete-evidence), [copies](../reference/profiler-rules.md#copy-evidence), [hotspots](../reference/profiler-rules.md#finding-expensive-paths), [wake sources](../reference/profiler-rules.md#wake-source-identity), [gauges](../reference/profiler-rules.md#gauges).

## Interpretation

100% CPU means one core. Spans include waits. Missing samples, sources, clocks and feedback remain unknown. Headless runs cannot establish physical latency or software-rendered GPU behavior.

## Memory

Branch stress saves `memory-diagnostics.md`, `stress.phases.json`, `memory-stats-*.json` and `memory-diagnostics.json` (also `report.json` `memory.phase_diagnostics`). `memory.drm` holds [counters](https://docs.kernel.org/gpu/drm-usage-stats.html#memory) per region.

- PSS, buffer capacity, image size, resident-page estimates and Vulkan allocations overlap: never add them or infer leaks from their difference.
- Swap evidence is SwapPss, faults and pressure stalls; host pressure alone does not prove WM swapping.
- Boundary observations perturb sessions; compare matching setups.
- Zero heap samples leave retention unknown. Missing readings, changed identities and resets invalidate deltas. Requested storage is not residency; GPU peaks need residency counters.
- `owners.current_surface_groups` groups bytes by category, basis and lazy state; check coverage.

Missed vblanks count frames with pending content.
