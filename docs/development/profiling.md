# Profiling

Investigate frames, CPU and memory with `stilra-profile`; diagnostics: [`stilra report`](../usage/troubleshooting.md).

## Record

```sh
stilra-profile record 30s
```

Manual control: `stilra-profile start`, `status`, `stop`. Add `--perf` for stacks. **Mod+Shift+F12** records 30 seconds; press again to save early. With `STILRA_PROFILE=1`, it saves the ongoing recording.

## Stress a branch

Inside `nix develop`:

```sh
just stress main
just stress feature/window-work
just stress HEAD --runs 1 -- --rounds 1
```

Bare names fetch `origin` branches; `HEAD`, explicit `refs/...` and known commit IDs use local objects. Default: three isolated release runs using that revision's Nix environment. Evidence and a ZIP go under `.target/stress/`. Failures retain evidence and stop repetition. Workload options follow `--`; output is automatic. Stress uses lavapipe.

Runtime directories are private; startup errors include exit status and stderr. Older revisions get umask `077`.

For window retention, use the [hidden-workspace benchmark](hidden-workspaces.md): baseline, creation, hiding, idle, return and destruction.

For SHM/blit comparisons, run `scripts/checks/wm-resource-bench BASE_REV OUTPUT_DIRECTORY` with Vulkan. Matching fixtures run three ABBA blocks with pixel checks (`bench-fast`, without desktop release validation). Agent VM runs this on `agent-vm-wm-*`; native copy-route verification remains under review.

## Results

Captures: `$XDG_STATE_HOME/stilra/profiles/`, default `~/.local/state/stilra/profiles/`. Review names, titles and paths before sharing the printed ZIP.

Read `report.md` and coverage notes; `report.json` is structured, `trace.json` opens in [Perfetto](https://ui.perfetto.dev). Rebuild: `stilra-profile report DIR_OR_ZIP`. See [memory diagnostics](memory-profiling.md).

Profile exports retain `report-stage.json` with stage and analysis timing. An unfinished stage does not establish the delay's cause.

## Interpretation

CPU uses one core as 100%. Elapsed spans include waits, even CPU-labelled fields. Missing sources, clocks, feedback and samples remain unknown.

Follow [memory accounting limits](memory-profiling.md); overlapping energy/GPU counters are not additive. Headless runs cannot establish physical display latency; software rendering cannot establish hardware GPU behavior.

Service/event joins require matching identities and reliable clocks. PipeWire delivery does not prove consumer use. Input timing needs a source timestamp, matching surface update and presentation feedback.

## Evidence

`report.json.work_costs` counts work; overlapping pixels do not prove removable GPU time. Planned readback and startup markers do not prove completion or readiness.

Details: [rules](../reference/profiler-rules.md), [trace](../reference/trace.md), [weights](../reference/benchmark-weights.md).

Legacy `wm --trace FILE` writes monotonic timestamp/event/argument lines on exit; ordering cannot establish latency.
