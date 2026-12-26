# Profiling

Use `stilra-profile` for performance and [`stilra report`](../usage/troubleshooting.md) for diagnostics.

## Record

- `stilra-profile start` and `stop`; `--perf` adds stacks. Recordings time the GPU. Timed captures stop only recordings they started.
- **Mod+Shift+F12** records until pressed again, then saves.
- `STILRA_PROFILE=1` saves ongoing ones (the resource sampler parks on idle).

[Capture details](profile-capture.md): workload, heap sites, symbols, full data.

## Stress a branch

```sh
just stress main
just stress HEAD --runs 1 -- --rounds 1
```

Bare names fetch `origin`. Nix defaults to three release runs with lavapipe. A failure stops repetition. `.target/stress/` keeps captures and ZIPs. Failed runs record `failure_kind` and keep `wm-log.txt` when compositor logs are available.

- `--workloads FILE` takes JSON argument arrays such as `[["--rounds","0"],["--hidden-workspace"]]`. Use it in place of inline `--` arguments. `--runs` repeats each workload. Batch manifests use schema 2 and ordinary manifests use schema 1.
- `.target/stilra-stress-build` retains two revisions, leased through collection. `STILRA_STRESS_CACHE=0` isolates the checkout.
- `just stress-baseline origin/dev` writes `.target/stress-baseline/<sha>/metrics.json` once per SHA. Cloud sessions start empty. Run the baseline once there. `just stress HEAD --against-baseline` requires matching host, profile, arguments and fitted shape, plus valid metrics per run. It writes `against-baseline.md`. Set `STILRA_STRESS_BASELINE_DIR` to relocate baselines.
- `STILRA_PROFILE_DIAGNOSTICS=1` logs finalization stages and CPU to stderr.

See [crate benchmarks](performance.md#crate-benchmarks) and [hidden window retention](hidden-workspaces.md).

## Results

Captures are in `${XDG_STATE_HOME:-~/.local/state}/stilra/profiles/`; rebuild with `stilra-profile report DIR_OR_ZIP`. Failed rebuilds restore prior products when possible. Unfinished `report-stage.json` stages are inconclusive. To read them: [stacks](../reference/profiler-rules.md#reading-incomplete-evidence), [copies](../reference/profiler-rules.md#copy-evidence), [hotspots](../reference/profiler-rules.md#finding-expensive-paths), [wake sources](../reference/profiler-rules.md#wake-source-identity), [gauges](../reference/profiler-rules.md#gauges).

## Interpretation

100% CPU means one core. Phase CPU uses raw samples when available. Captures contain `instructions.tsv` for whole-run counts. Spans include waits. Missing samples, sources, clocks and feedback stay unknown. Headless runs cannot establish physical latency or software-rendered GPU behavior.

## Memory

Branch stress saves `memory-diagnostics.md`, `stress.phases.json`, `memory-stats-*.json` and `memory-diagnostics.json` (also `report.json` `memory.phase_diagnostics`). `memory.drm` holds [counters](https://docs.kernel.org/gpu/drm-usage-stats.html#memory) per region.

- PSS, buffer capacity, image size, resident-page estimates and Vulkan allocations overlap: never add them or infer leaks from their difference.
- Swap evidence is SwapPss, faults and pressure stalls; host pressure alone does not prove WM swapping.
- Boundary reads perturb sessions. Compare matching setups. Missing readings, changed identities and resets invalidate deltas. Zero heap samples leave retention unknown. GPU peaks need residency counters. Compare requested bytes and residency as distinct observations.
- `owners.current_surface_groups` groups bytes by category, basis and lazy state; check coverage.

Missed vblanks count frames with pending content.
