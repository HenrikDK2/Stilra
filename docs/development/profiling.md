# Profiling

`stilra-profile` for performance, [`stilra report`](../usage/troubleshooting.md) for diagnostics.

## Record

```sh
stilra-profile record 30s
```

`stilra-profile start`, `status`, `stop`; `--perf` adds stacks. **Mod+Shift+F12** records 30 seconds; repeat to save early. `STILRA_PROFILE=1` saves ongoing recordings.

## Stress a branch

Inside `nix develop`:

```sh
just stress main
just stress feature/window-work
just stress HEAD --runs 1 -- --rounds 1
```

Bare names fetch `origin`; `HEAD`, `refs/...` and known commits use local objects. Default: three release runs in that revision’s Nix environment, private runtimes, umask `077` and lavapipe. Evidence/ZIP: `.target/stress/`. Failures stop repetition, retaining evidence.

`just stress HEAD --runs 1 --workloads FILE` accepts JSON argument arrays, e.g. `[["--rounds","0"],["--hidden-workspace"]]`. `--runs` repeats each workload. Cargo revalidates the pinned worktree; workloads get fresh runtime/evidence. Batch schema 2, ordinary schema 1. Forwarded `--` arguments conflict.

Nested timings overlap. They measure pipeline costs independently of desktop performance.

`STILRA_PROFILE_DIAGNOSTICS=1` logs finalization stages, monotonic time and process CPU to stderr. Bounded hidden runs enable it and snapshot owned processes before timeout cleanup; deadlines remain unchanged.

See [multiwindow measurements](multiwindow.md), [panel stress](panel-stress.md) and [retention](hidden-workspaces.md). `scripts/checks/wm-resource-bench BASE_REV OUTPUT_DIRECTORY` requires supported Vulkan: matching fixtures, three ABBA blocks, pixel checks. `bench-fast` does not validate release desktops; Agent VM runs it on `agent-vm-wm-*`; native copy-route verification remains under review.

## Results

Captures: `$XDG_STATE_HOME/stilra/profiles/`, default `~/.local/state/stilra/profiles/`. Check names, titles and paths before sharing. Check `report.md` [stacks](../reference/profiler-rules.md#reading-incomplete-evidence), [copies](../reference/profiler-rules.md#copy-evidence), [hotspots](../reference/profiler-rules.md#finding-expensive-paths), [wake sources](../reference/profiler-rules.md#wake-source-identity) and coverage. `trace.json` opens in [Perfetto](https://ui.perfetto.dev). Rebuild with matching binaries: `stilra-profile report DIR_OR_ZIP`.

Unfinished `report-stage.json` stages are inconclusive. [Bounded stress](hidden-workspaces.md) tries `perf inject --buildid-all` before listing IDs, falling back to the original recording.

## Interpretation

100% CPU means one core. Spans include waits. Missing samples, sources, clocks and feedback remain unknown. Follow [memory limits](memory-profiling.md); overlapping energy/GPU counters are not additive. Headless runs cannot establish physical latency; software rendering cannot establish hardware GPU behavior.

Joins require matching identities/clocks. Input timing needs source time, matching surface update and presentation feedback. PipeWire delivery does not prove consumption. Work counts and overlapping pixels do not measure removable GPU time; planned markers do not prove readiness.

Details: [rules](../reference/profiler-rules.md), [trace](../reference/trace.md), [weights](../reference/benchmark-weights.md). Legacy `wm --trace FILE` records monotonic events on exit, not physical latency.
