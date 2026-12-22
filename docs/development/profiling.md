# Profiling

Use `stilra-profile` for performance and [`stilra report`](../usage/troubleshooting.md) for diagnostics.

## Record

- `stilra-profile start` and `stop`; `--perf` adds stacks. Recordings time the GPU.
- **Mod+Shift+F12** records until pressed again, then saves.
- `STILRA_PROFILE=1` saves ongoing ones (the resource sampler parks on idle).

[Capture details](profile-capture.md): workload, heap sites, symbols, full data.

Component heap and wakeup summaries include Nix-wrapped processes whose filenames begin with a dot.

## Stress a branch

```sh
just stress main
just stress feature/window-work
just stress HEAD --runs 1 -- --rounds 1
```

- Bare names fetch `origin`.
- Default: three release runs under Nix with lavapipe.
- Evidence and ZIP: `.target/stress/`. A failure stops repetition.
- Builds cache in `.target/stilra-stress-build` (2 refs); `STILRA_STRESS_CACHE=0` bypasses it.

`--workloads FILE` takes JSON argument arrays, e.g. `[["--rounds","0"],["--hidden-workspace"]]`; `--runs` repeats each with fresh evidence (batch schema 2, ordinary 1; `--` arguments conflict). Failures record `failure_kind`, keep `wm-log.txt`.

### Baselines

`just stress-baseline origin/dev` stores compact metrics in `.target/stress-baseline/<sha>/metrics.json`, once per SHA (`STILRA_STRESS_BASELINE_DIR` moves it). `just stress HEAD --against-baseline` compares to it (same arguments, profile) into `against-baseline.md`. Cloud sessions start empty: run it once.

`STILRA_PROFILE_DIAGNOSTICS=1` logs finalization stages, CPU to stderr; bounded hidden runs enable it.

See [panel stress](performance.md#panel-stress) and [retention](hidden-workspaces.md). For one function or crate, use [`just bench`](performance.md#crate-benchmarks).

## Results

Captures: `${XDG_STATE_HOME:-~/.local/state}/stilra/profiles/`. Read [stacks](../reference/profiler-rules.md#reading-incomplete-evidence), [copies](../reference/profiler-rules.md#copy-evidence), [hotspots](../reference/profiler-rules.md#finding-expensive-paths), [wake sources](../reference/profiler-rules.md#wake-source-identity) and coverage. Rebuild with `stilra-profile report DIR_OR_ZIP`. [Gauges](../reference/profiler-rules.md#gauges): idle wakeups, per-process cost, faults, disk, client impact.

Unfinished `report-stage.json` stages are inconclusive. [Bounded stress](hidden-workspaces.md) tries `perf inject --buildid-all`, else the original recording.

## Interpretation

100% CPU means one core. Spans include waits. Missing samples, sources, clocks and feedback remain unknown. Headless runs cannot establish physical latency or software-rendered GPU behavior. Bench phase stamps read `CLOCK_MONOTONIC` from `Instant`'s Debug form, old or new field names.

## Memory

Branch stress saves `memory-diagnostics.md` plus `stress.phases.json` (phases), `memory-stats-*.json` (owner checkpoints) and `memory-diagnostics.json` (comparison; also `report.json` `memory.phase_diagnostics`). `memory.drm` in `report.json` holds [counters](https://docs.kernel.org/gpu/drm-usage-stats.html#memory) per region. Swap evidence: SwapPss, faults, pressure stalls; host pressure alone does not prove WM swapping.

Boundary observations perturb sessions; compare matching setups. PSS, buffer capacity, image size, resident-page estimates and Vulkan allocations overlap: never add them or infer leaks from their difference. Zero heap samples leave retention unknown; missing readings, changed identities and resets invalidate deltas. `owners.current_surface_groups` groups bytes by category, basis and lazy state; check coverage. Requested storage is not residency; GPU peaks need residency counters.

Missed vblanks count frames with pending content.
