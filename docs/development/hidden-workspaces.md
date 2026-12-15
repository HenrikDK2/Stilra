# Measure hidden-window retention

Use this workload to compare resources across a complete window lifecycle. Follow [performance methodology](performance.md) and [memory interpretation](memory-profiling.md).

## Run

Inside `nix develop`, from the repository root:

```sh
just bench-stress --hidden-workspace --windows 20
just stress HEAD --runs 1 -- --hidden-workspace --windows 20
just bench-stress --hidden-workspace --render-node /dev/dri/renderD128
```

`bench-stress` measures the working tree; `stress HEAD` measures the committed revision in an isolated release build. Use matching build profiles and settings for comparisons. See [branch stress](profiling.md#stress-a-branch) for repeats and saved artifacts.

This mode uses 20 static SHM windows by default, excluding mixed workloads. It verifies an empty baseline, creates windows on workspace 1, switches to empty workspace 2, waits at hidden idle, returns to the same windows, destroys their client processes and verifies an empty final scene. Completed phases persist before subsequent work begins; scene observations verify counts, placement and surface identities.

The bounded collector indexes CPU build IDs in session scratch to avoid redundant stack unwinding. Decoding and export retain original samples.

## Read results

`hidden-workspace.json` records settings, completed stages, observed scenes, client exits and failures. The profile includes `stress.phases.json`, owner checkpoints, `memory-diagnostics.md`, `report.json` and traces. Branch runs preserve these files and logs in the ZIP under `.target/stress/`.

`scene_confirmations` measures key-send to confirmed headless scene, including dump overhead. Bounded input and recorder waits report failures while preserving available evidence. Errors identify retained captures or the original session directory when copying fails.

Read phase boundaries alongside process CPU/PSS, DRM memory categories and compositor owners such as textures, render targets, caches and staging. Samples can miss short peaks; unavailable counters are not zero. Shared client/compositor buffers and logical owner sizes overlap. Do not infer physical VRAM ownership or leaks by adding them.

The default uses lavapipe: its memory is host RAM. `--render-node` requests hardware; missing selection evidence or software fallback fails that run. `renderer` records observed device/driver information; `hidden-workspace.wm.log` preserves selection logs. Hardware comparisons require matching driver, output, scale, workload and instrumentation. Headless observations do not establish physical display latency. Record collection overhead and return responsiveness alongside retained memory; lower residency alone does not establish an improvement.
