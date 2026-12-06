# Stage 2 component inventory

The private desktop used release `2c39369d` on CPU pair 2,10 through slot 0. Eight A/A pairs per size and renderer gave 16 observations in each column. The table ranks components by their largest median endpoint. Watcher entries time the first snapshot from session start. NetworkManager and polkit entries time registration from session start. The session endpoint is the compositor socket announcement.

| Endpoint | 1920×1080 software, ms | 1920×1080 Vulkan, ms | 5120×1440 software, ms | 5120×1440 Vulkan, ms |
| --- | ---: | ---: | ---: | ---: |
| Print to editor map | 47.21 | 83.46 | 119.71 | 225.96 |
| Lock launch to drawn | 73.03 | 61.09 | 224.85 | 168.02 |
| Greeter launch to drawn | 41.22 | 135.00 | 68.77 | 151.56 |
| Audio snapshot | 37.82 | 121.93 | 46.43 | 109.57 |
| Battery snapshot | 28.84 | 120.54 | 44.40 | 108.00 |
| Network snapshot | 28.74 | 120.43 | 44.01 | 105.53 |
| Polkit registration | 22.15 | 90.80 | 27.60 | 89.20 |
| Session socket ready | 18.68 | 87.42 | 23.15 | 85.77 |
| NetworkManager agent registration | 16.95 | 60.14 | 17.20 | 60.11 |
| Power menu launch to map | 27.31 | 22.78 | 30.38 | 28.90 |
| Calibrate launch to map | 13.41 | 15.64 | 27.25 | 18.37 |
| Notify to toast map | 2.52 | 2.62 | 3.07 | 2.60 |
| GlobalShortcuts.CreateSession response | 2.08 | 2.27 | 2.18 | 2.31 |

The inventory also sampled wallpaper after its optimization round. Launch to map medians were 78.33/106.91 ms at 1920×1080 and 89.88/113.51 ms at 5120×1440, software/Vulkan.

At 5120×1440 across both renderers, median settled process PSS was 91.52 MiB for the greeter, 89.78 MiB for the editor, 65.49 MiB for clipboard retention after editor close, 30.51 MiB for active lock, 11.22 MiB for calibration, and 7.67 MiB for the power menu. The idle panel with watchers attached to private bus and PulseAudio fixtures used 8.61 MiB, the portal 1.87 MiB, the lock watcher 1.52 MiB, wallpaper 1.33 MiB, and the session launcher 0.69 MiB. The sampler recorded 3.09 MiB RSS for polkit.

Reproduce the inventory with `WM_BENCH_SLOT=0 nix develop -c taskset -c 2,10 just bench-ram BASE BASE --pairs 8 --watchers --output .target/components-inventory.jsonl`. See the [benchmark guide](README.md) for snapshot setup and the [desktop cost ranking](cost-ranking.md) for compositor, Xwayland, panel and files measurements.
