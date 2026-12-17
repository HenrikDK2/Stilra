# Profiling

`stilra-profile` for performance, [`stilra report`](../usage/troubleshooting.md) for diagnostics.

## Record

`stilra-profile start` and `stop`; `--perf` adds stacks. Recordings time the GPU. **Mod+Shift+F12** records until pressed again, then saves. `STILRA_PROFILE=1` saves ongoing recordings. See [capture details](profile-capture.md): workload, heap sites, lost events.

## Stress a branch

Inside `nix develop`:

```sh
just stress main
just stress feature/window-work
just stress HEAD --runs 1 -- --rounds 1
```

Bare names fetch `origin`. Default: three release runs in that revision’s Nix environment with lavapipe. Evidence and ZIP: `.target/stress/`; failures stop repetition. Builds are cached in `.target/stilra-stress-build` (2 refs); `STILRA_STRESS_CACHE=0` bypasses.

`--workloads FILE` accepts JSON argument arrays, e.g. `[["--rounds","0"],["--hidden-workspace"]]`; `--runs` repeats each workload, which gets fresh runtime and evidence. Batch schema 2, ordinary schema 1. Forwarded `--` arguments conflict. Failed runs record `failure_kind`, keep `wm-log.txt`.

`STILRA_PROFILE_DIAGNOSTICS=1` logs finalization stages and CPU to stderr; bounded hidden runs enable it.

See [panel stress](performance.md#panel-stress) and [retention](hidden-workspaces.md). For one function or crate, use [`just bench`](performance.md#crate-benchmarks).

## Results

Captures: `$XDG_STATE_HOME/stilra/profiles/`, default `~/.local/state/stilra/profiles/`. Read `report.md` [stacks](../reference/profiler-rules.md#reading-incomplete-evidence), [copies](../reference/profiler-rules.md#copy-evidence), [hotspots](../reference/profiler-rules.md#finding-expensive-paths), [wake sources](../reference/profiler-rules.md#wake-source-identity) and coverage. Rebuild with `stilra-profile report DIR_OR_ZIP`. [Gauges](../reference/profiler-rules.md#gauges): idle wakeups, per-process cost, faults, disk, client impact.

Unfinished `report-stage.json` stages are inconclusive. [Bounded stress](hidden-workspaces.md) tries `perf inject --buildid-all`, falling back to the original recording.

## Interpretation

100% CPU means one core. Spans include waits. Missing samples, sources, clocks and feedback remain unknown. Headless runs cannot establish physical latency, nor software rendering GPU behavior.

## Memory

Branch stress saves `memory-diagnostics.md` and structured evidence: `stress.phases.json` (phase observations), `memory-stats-*.json` (owner checkpoints) and `memory-diagnostics.json` (comparison, also in `report.json` under `memory.phase_diagnostics`). `memory.drm` in `report.json` has total, shared, resident, active and purgeable [counters](https://docs.kernel.org/gpu/drm-usage-stats.html#memory) per region. Swap evidence: SwapPss, page faults, pressure stall counters; host pressure does not prove WM-caused swapping.

Boundary observations perturb the session; compare matching setups. PSS, buffer capacity, logical image size, resident-page estimates and Vulkan allocations overlap; never add them or subtract them from PSS to infer a leak. Zero heap samples leave retention unknown; missing readings, changed identities and resets invalidate deltas. `owners.current_surface_groups` groups bytes by category, basis and lazy state; check coverage. Requested storage does not prove residency, so GPU peaks need residency counters.

Missed vblanks count only frames with pending content.
