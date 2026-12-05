# Headless compositor comparison, 2026-12-04

Sway Pixman has the lowest compositor CPU cost at both sizes. At 5120×1440, wm used 1.445 ms of CPU per delivered callback, against 0.030 ms for Pixman and 1.195 ms for Sway GLES2. The GLES2 result matters because CPU per second alone looks almost tied while Sway delivers 125 callbacks/s to wm’s 102. At 1920×1080, the corresponding CPU costs were 0.387, 0.032 and 0.402 ms/callback.

wm started fastest and had the smallest empty-process PSS at both sizes. Once a client was visible, Sway Pixman used 51.3 MiB less than wm at 5120×1440. All five configurations recorded zero median idle wakeups during the one-second observation window.

### 1920x1080

| Metric | wm · CPU | Sway · Pixman | Sway · GLES2 GPU | Sway · Vulkan GPU | KWin · GPU |
|---|---:|---:|---:|---:|---:|
| Callback p50 (ms) | 8.74 | 8.01 | 8.01 | 8.01 | 16.70 |
| Callback p99 (ms) | 8.99 | 8.28 | 8.05 | 8.02 | 17.31 |
| Delivered callbacks/s | 114.4 | 124.5 | 124.8 | 124.9 | 59.9 |
| Active CPU (ms/s) | 44.3 | 4.0 | 50.2 | 905.8 | 38.9 |
| Empty idle CPU (ms/s) | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 |
| Idle voluntary switches/s | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |
| Empty PSS (MiB) | 10.2 | 15.3 | 56.4 | 59.7 | 131.6 |
| One visible client PSS (MiB) | 26.1 | 15.3 | 64.4 | 67.7 | 139.5 |
| Launch to first callback (ms) | 14.8 | 25.2 | 79.5 | 101.9 | 275.0 |
| Key p50 (µs) | 17.7 | 15.9 | 15.3 | 16.6 | — |
| Key p99 (µs) | 31.0 | 30.9 | 35.6 | 26.6 | — |

### 5120x1440

| Metric | wm · CPU | Sway · Pixman | Sway · GLES2 GPU | Sway · Vulkan GPU | KWin · GPU |
|---|---:|---:|---:|---:|---:|
| Callback p50 (ms) | 9.71 | 8.01 | 8.01 | 27.61 | 16.66 |
| Callback p99 (ms) | 10.99 | 8.27 | 8.04 | 48.87 | 18.36 |
| Delivered callbacks/s | 102.1 | 124.8 | 124.8 | 33.6 | 60.0 |
| Active CPU (ms/s) | 147.6 | 3.8 | 149.1 | 999.9 | 83.7 |
| Empty idle CPU (ms/s) | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 |
| Idle voluntary switches/s | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |
| Empty PSS (MiB) | 30.3 | 35.3 | 56.6 | 59.5 | 131.6 |
| One visible client PSS (MiB) | 86.6 | 35.3 | 84.7 | 87.6 | 159.8 |
| Launch to first callback (ms) | 20.3 | 36.5 | 78.4 | 134.1 | 240.6 |
| Key p50 (µs) | 13.2 | 16.0 | 14.8 | 16.8 | — |
| Key p99 (µs) | 25.7 | 40.7 | 26.0 | 31.7 | — |

## Reading the comparison

- Median of three independent compositor launches per cell on Ryzen 7 5800X3D, RX 7900 XTX, kernel `7.3.7-cachyos-lto`, repository `27b7bd37`. wm used its in-memory CPU renderer. Sway 1.12 logs identified Pixman, radeonsi GLES2 and RADV Vulkan. KWin 6.8.3 used its virtual backend. Its process reported positive amdgpu graphics-engine time through render-node fdinfo.
- Every run used the same release `wm-bench surface commits` client. It reattaches one unchanged output-sized XRGB8888 SHM buffer, declares full damage, requests one frame callback and commits again from the callback handler. Each run contributes 120 consecutive intervals after warmup. Commit-to-next-commit is a proxy for commit-to-callback and includes client dispatch and request preparation. It measures neither physical presentation nor the cost of generating new client pixels. The client requests a normal toplevel, so the benchmark controls buffer size but does not enforce a fullscreen shell state.
- CPU is the sum of compositor thread scheduler time around the callback sample, divided by elapsed sample time. The desktop bench reads just the main thread. Including render workers makes CPU cost comparable across implementations. Helpers, client CPU and GPU execution time are excluded. Headless backend buffer reuse, direct submission and compositor policy can change how much work full damage causes. These results rank this client path only.
- wm and Sway targeted 120 Hz. KWin’s virtual output defaulted to 60 Hz. Its active CPU row measures that actual rate. Sway Vulkan’s wide run also missed the target, with run-level p99 from 43.7 to 144.5 ms. wm’s wide CPU ranged from 117 to 218 ms/s. CPU per callback above is the median of per-run ratios.
- Empty idle and PSS were sampled after disconnecting the animated surface and settling for 300 ms. Wakeups use voluntary context switches across compositor threads over one second. PSS comes from compositor smaps_rollup and includes retained buffers. The one-client sample follows 300 ms with a static output-sized surface. A virtual keyboard connection remains open where supported.
- Startup ends at the first mapped-surface callback, including discovery, client setup and initial rendering. Sway requires the virtual keyboard client before the surface client because the latter binds a seat keyboard unconditionally. One 1080p smoke run for wm and KWin launched the keyboard after the animated surface. That run counts toward the three-run cap. Key rows use 100 serial virtual-key taps per run, from sender timestamp to receipt of the press in the focused client. KWin did not expose the virtual-keyboard interface used by this client.
- Hyprland 0.57.2 failed in the render-node-only sandbox with `CBackend::create() failed!` before creating a Wayland socket. Its headless output command requires a running compositor. niri 26.04’s packaged entry point passes `false` for the headless constructor argument. With both display variables unset it selects the TTY backend, so it was skipped. [Hyprland output command](https://wiki.hypr.land/configuring/core/advanced-configuration/using-hyprctl/) · [niri entry point](https://github.com/niri-wm/niri/blob/v26.04/src/main.rs) · [niri backend selection](https://github.com/niri-wm/niri/blob/v26.04/src/niri.rs)

## Repeat on this machine

```sh
nix develop -c cargo build --locked --release
nix shell nixpkgs#bubblewrap nixpkgs#sway nixpkgs#hyprland -c scripts/bench/bench-competitors
```

The runner uses system KWin, emits one JSON object per run, and locks `/tmp/wm-bench.lock` per launch. Use `--case sway-gles2 --size 5120x1440 --runs 1` for one cell. Each launch gets private mount, PID and network namespaces, runtime directory and D-Bus. Only GPU cases see the render node. The PID namespace tears down remaining helpers at exit.
