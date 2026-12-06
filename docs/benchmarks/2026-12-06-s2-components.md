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

## Interaction baselines

These are medians of the per-repeat p50 and p99 in ms. Both sides used the same
release on CPU pair 2,10, with 8 A/A pairs and 16 measured interactions per side.

| Endpoint | 1920×1080 software p50 / p99 | 1920×1080 Vulkan p50 / p99 | 5120×1440 software p50 / p99 | 5120×1440 Vulkan p50 / p99 |
| --- | ---: | ---: | ---: | ---: |
| Power menu configure to commit | 6.182 / 12.534 | 6.147 / 11.377 | 6.173 / 11.175 | 6.141 / 11.913 |
| Power menu Escape to exit | 1.296 / 3.601 | 1.131 / 2.746 | 2.146 / 4.120 | 1.126 / 1.864 |
| Calibrate key to commit | 0.192 / 0.242 | 0.192 / 0.209 | 0.332 / 0.555 | 0.335 / 0.620 |

The power-menu control scored +18.68% with identical binaries. Its tail timings
need a control when interpreting changes of that size. The calibration control
scored +0.10%.

## Editor trial

The fixed base was `96cccf5e`. The trial fused shading with the capture copy,
bulk-copied clipped native-size rows, and preallocated the PNG crop. Both sides
used CPU pair 2,10, with 8 AB/BA pairs and 16 measured interactions per side.
The values are per-repeat p99 medians in ms.

| Endpoint | 1920×1080 software | 1920×1080 Vulkan | 5120×1440 software | 5120×1440 Vulkan |
| --- | ---: | ---: | ---: | ---: |
| Configure to commit | 26.43 → 19.30 | 22.83 → 20.16 | 68.72 → 73.22 | 67.20 → 52.89 |
| Annotate to commit | 12.34 → 8.55 | 11.13 → 9.54 | 48.93 → 35.98 | 38.55 → 38.49 |
| Save to publish | 28.15 → 26.74 | 28.68 → 29.74 | 43.04 → 40.38 | 37.06 → 33.54 |

The bundle scored +6.43%. On software at 1920×1080, the gate flagged the final
compositor RSS (14,612 → 16,434 KiB) and PSS (12,026 → 13,852 KiB). The stripped
screenshot binary grew from 1,531,680 to 1,533,400 bytes.

The isolated 1920×1080 software rerun used the same pair and sample counts. It
cleared the gate with 16,432 KiB RSS and 13,854 KiB PSS on both sides. Annotation
p99 fell from 13.85 to 10.89 ms, and the isolated score was +9.23%. The annotated
PNG matched byte for byte with the same rendered wallpaper at this setting.
The recorded-frame comparison timed out on 1920×1080 Vulkan. The screenshot
journey passed on both renderers.

The kept change covers the two paint optimizations. Main gained direct crop-row
encoding in `85e33f6a` during the round, which superseded crop preallocation.
The table measures the original bundle on its fixed base.

Reproduce the round with `WM_BENCH_SLOT=0 nix develop -c taskset -c 2,10 just
bench-ab BASE CANDIDATE --area components --only editor_frames --pairs 8
--iterations 16`. Replace `editor_frames` with `osd_frames` or `calibrate_frames`
and use identical releases to reproduce the controls.

The trial followed [Skia's contiguous sprite blits] and [image-png's row
writes]. [Wayland damage tracking] was also reviewed. The editor already tracks
buffer damage and sends changed bounds, so this round left its damage model intact.

[Skia's contiguous sprite blits]: https://skia.googlesource.com/skia.git/%2B/d0b84eceadc6a212c8fdeaec9abd9f33f6be56ca/src/core/SkBlitter_Sprite.cpp
[image-png's row writes]: https://github.com/image-rs/image-png/blob/master/src/encoder.rs
[Wayland damage tracking]: https://cgit.freedesktop.org/wayland/wayland/tree/protocol/wayland.xml
