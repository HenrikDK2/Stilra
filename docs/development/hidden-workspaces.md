# Measure hidden-window retention

Measure what hidden windows cost in memory and CPU. Follow [performance methodology](performance.md) and [memory](profiling.md#memory).

## Run

Inside `nix develop`, from the repository root:

```sh
just bench-stress --hidden-workspace --windows 20
just stress HEAD --runs 1 -- --hidden-workspace --windows 20
just bench-stress --hidden-workspace --render-node /dev/dri/renderD128
```

`bench-stress` measures the working tree. `stress HEAD` uses an isolated release build of the commit. Match build profiles and settings. See [branch stress](profiling.md#stress-a-branch).

Starting empty, the default workload creates 20 static SHM windows on workspace 1, switches to empty workspace 2, idles, returns, destroys the clients and verifies an empty scene. Each phase saves observations of placement, identities and counts. The collector indexes CPU build IDs in session scratch to avoid redundant stack unwinding and preserves original samples.

## Read results

`hidden-workspace.json` records settings, stages, scenes, client exits and failures. Branch archives under `.target/stress/` include logs, `stress.phases.json`, owner checkpoints, `memory-diagnostics.md`, `report.json` and traces.

`scene_confirmations` measures key-send to confirmed headless scene, including dump overhead. Input and recorder timeouts preserve available evidence. Copy failures identify the retained session.

Compare phase CPU/PSS, DRM memory, textures, targets, caches and staging. Samples can miss peaks. Missing counters are unknown. Shared buffers and logical owners overlap, so adding them overstates usage.

Lavapipe uses host RAM. Hardware runs with `--render-node` require proven selection in `renderer` and `hidden-workspace.wm.log`. Match driver, output, scale, workload and instrumentation. Check collector overhead and return responsiveness. Headless results cannot establish physical display latency.

## Hidden native-scale SHM

Hide a small window. Commit 4380 × 2504 pixels at buffer scale 2 on a 1.15× output. After two seconds, generate one unrelated frame. Compare matching idle intervals, reveal, partial updates, repeated reveal and output scale changes.

Outside login, lock, animations and 500 ms after input, `wm-downscale-scaled` can reuse a current texture or compact one hidden image on a worker. Source and target limits are 48 and 16 MiB with ≥8 MiB savings. Stale results are discarded. No extra frame is requested. The first reveal uploads the snapshot to a physical render target. Measure that upload separately, then check that small native updates and repeated reveals reuse the target without rebuilding the full native image. A scale change rereads the client's last buffer.

Test full and bottom-right SHM updates after downscaling. Damage uses source buffer coordinates. Vulkan stages the rows in a temporary source texture before resampling into the smaller target. Change the source size while keeping the physical size fixed and verify the image rebuilds.
