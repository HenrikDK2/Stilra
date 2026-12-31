# Measure hidden-window retention

What hidden windows cost in memory and CPU. Follow [performance methodology](performance.md) and [memory interpretation](profiling.md#memory).

## Run

Inside `nix develop`, from the repository root:

```sh
just bench-stress --hidden-workspace --windows 20            # working tree
just stress HEAD --runs 1 -- --hidden-workspace --windows 20  # release build of the commit
just bench-stress --hidden-workspace --render-node /dev/dri/renderD128
```

The default creates 20 static SHM windows on workspace 1, idles on empty workspace 2, returns, destroys the clients and verifies an empty scene. Match build profiles and settings.

## Read results

`hidden-workspace.json` records settings, stages, scenes, client exits and failures. Archives under `.target/stress/` add logs, `stress.phases.json`, owner checkpoints, `memory-diagnostics.md`, `report.json` and traces.

- Compare phase CPU/PSS, DRM memory, textures, targets, caches and staging. Samples can miss peaks, missing counters are unknown, and shared buffers and logical owners overlap, so adding them overstates usage.
- `scene_confirmations` times key-send to confirmed headless scene, including dump overhead.
- Lavapipe uses host RAM. Hardware runs need proven selection in `renderer` and `hidden-workspace.wm.log`, with matching driver, output, scale, workload and instrumentation; check collector overhead and return responsiveness. Headless results cannot establish physical display latency.

## Hidden native-scale SHM

To test hidden native-scale downscaling: hide a small window, commit 4380 × 2504 pixels at buffer scale 2 on a 1.15× output, and after two seconds generate one unrelated frame. Compare matching idle intervals, reveal, partial updates, repeated reveal and output scale changes.

Downscaling reuses a current texture or compacts one hidden image on a worker, outside login, lock, animations and 500 ms after input. Source and target limits are 48 and 16 MiB with ≥8 MiB savings; stale results are discarded and no extra frame is requested. Measure the first reveal's upload separately; small native updates and repeated reveals must then reuse the target. A scale change rereads the client's last buffer.

Test full and bottom-right SHM updates after downscaling (damage is in source buffer coordinates), and a source size change at fixed physical size, which must rebuild the image.
