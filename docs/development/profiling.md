# Profiling

Investigate slow frames, CPU and memory with `stilra-profile`; general diagnostics: [`stilra report`](../usage/troubleshooting.md).

## Record

```sh
stilra-profile record 30s
```

Manual control: `stilra-profile start`, `stilra-profile status`, `stilra-profile stop`. Add `--perf` to `record`/`start` for stacks. **Mod+Shift+F12** records 30 seconds; press again to save early. With `STILRA_PROFILE=1`, it saves the ongoing recording.

## Stress a branch

Inside `nix develop`:

```sh
just stress main
just stress feature/window-work
just stress HEAD --runs 1 -- --rounds 1
```

Bare names fetch `origin` branches; `HEAD`, explicit `refs/...` and known commit IDs use local objects. Default: three isolated release runs in the selected revision's Nix environment. Captures, logs, revision metadata and a ZIP go under `.target/stress/`. Failures retain evidence and stop repetition. Workload options follow `--`; output is automatic. Stress uses lavapipe.

Runtime directories are private; startup errors include exit status and stderr. Older revisions get umask `077`.

For window retention, use the [hidden-workspace benchmark](hidden-workspaces.md): baseline, creation, hiding, idle, return and destruction.

## Results

Captures: `$XDG_STATE_HOME/stilra/profiles/`, default `~/.local/state/stilra/profiles/`. Saving prints the ZIP path. Review app names, window titles and paths before sharing.

Read `report.md` and its coverage notes; `report.json` is structured, `trace.json` opens in [Perfetto](https://ui.perfetto.dev). Rebuild: `stilra-profile report DIR_OR_ZIP`. For RAM growth, read [memory diagnostics](memory-profiling.md).

## Interpretation

Process CPU uses one core as 100%. Elapsed spans, including some CPU-labelled fields, include blocking/scheduling waits and may exceed process CPU. Compare samples; missing sources, clocks, feedback and samples remain unknown.

Follow [memory accounting limits](memory-profiling.md); overlapping energy/GPU counters are not additive. Headless runs cannot establish physical display latency; software rendering cannot establish hardware GPU behavior.

Service/event joins require matching identities and reliable clocks. PipeWire delivery does not prove consumer use. Input timing needs a source timestamp, matching surface update and presentation feedback.

## Evidence

`report.json` groups counts, totals and peaks under `work_costs`. Overlapping pixels do not measure GPU time or prove removable work. Planned readback does not prove device completion; host timing includes waits. Startup markers do not prove companion readiness.

Field owners: [services](../../packages/wm/stilra-profile/src/services/join.rs), [resources](../../packages/wm/stilra-profile/src/resources/summary.rs), [memory](../../packages/wm/stilra-profile/src/memory/mod.rs), [work](../../packages/wm/stilra-profile/src/work). Interpretation: [rules](../reference/profiler-rules.md), [trace](../reference/trace.md), [benchmark weights](../reference/benchmark-weights.md).

Legacy `wm --trace FILE` writes monotonic timestamp/event/argument lines on exit. Ordering alone cannot establish physical latency.
