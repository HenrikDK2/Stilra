# Desktop cost ranking

Baseline `25c06634` on CPUs 3,11. Software and Vulkan used matching seeded content. Vulkan used a render node. Fixed KMS was modeled at 120 Hz (8.33 ms/frame). Physical vblank, VRR, scanout and key-to-photon await hardware.

Rank game and input first, then visible stalls, continuous cost and occasional effects. Use the [usage profile](usage-profile.md) for frequency. Reproduce via the [benchmark guide](README.md).

## Current baseline

[Stage 2 matrix](stage2-25c06634.json): medians of three 1,000-sample sessions. See the [later renderer comparison](2026-12-05-s2-renderer-comparison.md) for wider coverage and game repeats.

| Workload at 5120×1440 | Software p50 / p99, ms | Vulkan p50 / p99, ms | Software misses per 1,000 | Vulkan misses per 1,000 |
| --- | ---: | ---: | ---: | ---: |
| Fixed-game flip interval, loaded | 16.666 / 24.999 | 16.666 / 16.666 | 748–981 | 724–920 |
| Fixed-game key to flip, loaded, full damage | 16.592 / 16.604 | 16.592 / 24.900 | 942–973 | 903–982 |
| Fixed-game flip interval, idle | 8.333 / 16.666 | 8.333 / 8.333 | 17–156 | 2–133 |
| Fixed-game key to flip, idle, full damage | 8.260 / 8.273 | 8.260 / 16.588 | 8–45 | 0–188 |
| Fixed-game key to flip, loaded, cell damage | 8.270 / 8.276 | 8.269 / 8.275 | 0–16 | 0–3 |

| Desktop matrix, software unless stated | 1920×1080 p50 / p99, ms | 5120×1440 p50 / p99, ms |
| --- | ---: | ---: |
| Video commit to frame, stock | 1.184 / 1.626 | 4.088 / 6.529 |
| Video commit to frame, effects | 2.547 / 4.852 | 8.911 / 16.591 |
| Video commit to frame, stock Vulkan | 3.102 / 3.915 | 6.530 / 11.252 |
| Video commit to frame, Vulkan effects | 2.546 / 3.874 | 7.442 / 10.085 |
| Video commit to frame, scale 1.5 | 9.855 / 13.782 | 30.841 / 35.442 |
| Video commit to frame, Vulkan scale 1.5 | 1.485 / 2.403 | 2.844 / 4.860 |
| Browser resize, stock | 14.551 / 21.411 | 51.268 / 74.368 |
| Browser resize, effects | 18.219 / 29.568 | 60.218 / 77.843 |
| Focused key delivery | 0.025 / 0.031 | 0.025 / 0.050 |

## Remaining costs

| Rank | Workload | Cost | Where to look |
| ---: | --- | --- | --- |
| 1 | Wide fixed-refresh game cadence | Loaded 16.666 ms p50 and 724–981 misses per 1,000, idle 2–156 misses per 1,000 | Late client commits, then compositor readiness |
| 2 | Wide game key to flip under load, full damage | 16.604 ms software / 24.900 ms Vulkan p99, 903–982 misses per 1,000 | Producer buffer work after key receipt |
| 3 | Focused key delivery versus sway | 36.3 µs wm / 33.9 µs sway-pixman p99 at wide size | Event wait and seat dispatch |
| 4 | Wide drag over a committing tile with software effects | 98.979 / 111.264 ms p50 / p99 | Blur invalidation on motion and underlay damage |
| 5 | Browser resize with software effects | 29.568 ms at 1080p / 77.843 ms wide p99 | Configure, client reallocation and repaint |
| 6 | Software video at scale 1.5 | 13.782 ms at 1080p / 35.442 ms wide p99 | Software scaling and upload |
| 7 | Wide video at native scale | 16.591 ms software with effects / 11.252 ms stock Vulkan p99 | Blur invalidation, blending and fence readiness |
| 8 | 1080p software composition CPU versus sway Pixman | 1.172 / 0.355 CPU ms per callback | Damage, buffer copy and repaint cost at matched cadence |
| 9 | Wide photo fade under software blur and frost | 59.219 / 93.887 ms p50 / p99 | Backdrop rebuild and filtering during slide animation |
| 10 | Wide software video with ICC LUT | 72.728 ms p50, 75.097 ms median run max with HDR off | Full-damage output color conversion |

## Peer comparisons

[Stock peer pairs](stage2-25c06634-competitors.json). Stock sway uses direct scanout. KWin virtual ran near 60 Hz and exposed no virtual keyboard. Callback timing includes refresh pacing.

| Stock peer and size | wm / peer Hz | wm / peer callback p99, ms | wm / peer CPU ms/callback | wm / peer mapped PSS, MiB | wm / peer key p99, µs |
| --- | ---: | ---: | ---: | ---: | ---: |
| sway Pixman, 1920×1080 | 120.35 / 124.78 | 8.563 / 8.159 | 1.032 / 0.040 | 36.41 / 20.60 | 36.7 / 31.5 |
| sway Pixman, 5120×1440 | 119.37 / 124.73 | 9.891 / 9.397 | 2.311 / 0.045 | 117.13 / 38.03 | 36.3 / 33.9 |
| sway GLES2, 1920×1080 | 120.36 / 124.74 | 9.389 / 8.692 | 1.357 / 0.593 | 36.41 / 69.69 | 37.3 / 35.0 |
| sway GLES2, 5120×1440 | 61.68 / 97.46 | 20.539 / 14.097 | 4.110 / 3.319 | 117.13 / 89.83 | 41.2 / 36.4 |
| sway Vulkan, 1920×1080 | 119.48 / 87.39 | 11.072 / 14.228 | 1.726 / 8.877 | 36.40 / 61.14 | 37.3 / 38.0 |
| sway Vulkan, 5120×1440 | 55.28 / 23.47 | 26.293 / 77.514 | 5.673 / 34.127 | 117.13 / 89.80 | 34.1 / 34.6 |
| KWin virtual, 1920×1080 | 120.15 / 59.92 | 9.720 / 19.500 | 1.621 / 1.698 | 36.40 / 197.88 | 34.8 / — |
| KWin virtual, 5120×1440 | 61.20 / 59.99 | 21.535 / 22.443 | 5.121 / 3.862 | 117.13 / 238.77 | 35.1 / — |

The [forced-composition pairs](stage2-25c06634-composed.json) measured 0.355 CPU ms/callback for 1080p sway Pixman and 1.172 for wm near 120 Hz. Nested pairs below ran under KWin at 60 Hz and count only the nested compositor.

| Nested size | wm / Hyprland Hz | Callback p99, ms | CPU ms/callback | Mapped PSS, MiB | Key p99, µs |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1920×1080 | 60.00 / 59.99 | 17.989 / 18.120 | 2.334 / 0.886 | 44.38 / 109.36 | 51.4 / 242.1 |
| 5120×1440 | 57.96 / 60.00 | 21.929 / 17.982 | 7.535 / 0.756 | 145.36 / 111.88 | 51.2 / 60.1 |

## Workload controls

[Audit pairs, minima and content hashes](stage2-25c06634-audit.json). Effects used seeded photos and updating clients. See the raw pairs for tail spread and timeouts.

| Control | 1920×1080 | 5120×1440 |
| --- | ---: | ---: |
| Workspace switch with effects, p50 / p99 | 0.876 / 1.129 ms | 14.646 / 18.751 ms |
| Warm layout with effects, p50 / p99 | 27.929 / 39.474 ms | 41.787 / 52.233 ms |
| Layout with new content and effects, p50 / p99 | 27.663 / 40.094 ms | 40.908 / 49.203 ms |
| Window map with effects, p50 / p99 | 21.978 / 25.844 ms | 37.462 / 49.539 ms |
| Window unmap with effects, p50 / p99 | 9.646 / 13.121 ms | 39.203 / 49.933 ms |
| Input to first frame, drag over a committing tile, p50 / p99 | 35.207 / 40.621 ms | 98.979 / 111.264 ms |
| Pointer sweep dispatch, p50 / p99 | 70.2 / 119.7 µs | 70.1 / 152.8 µs |
| Seeded foot output launch, p50 / p99 | 85.544 / 91.390 ms | 156.601 / 166.435 ms |
| ARGB CSD shadow and terminal line damage, p50 / p99 | 0.124 / 0.190 ms | 0.181 / 0.384 ms |
| X11 focused key receipt, p50 / p99 | 48.32 / 70.43 µs | 47.73 / 72.15 µs |
| X11 mixed focus to frame, p50 / p99 | 0.052 / 0.082 ms | 0.070 / 0.106 ms |
| X11 warm map to frame, p50 / p99 | 0.835 / 1.143 ms | 3.322 / 4.858 ms |
| X11 cold connect to frame, median | 73.570 ms | 73.903 ms |
| Photo wallpaper callback to commit, p50 / p99 | 1.866 / 2.331 ms | 5.364 / 6.974 ms |
| Effects redraw composition, p50 / p99 | 1.080 / 1.720 ms | 6.096 / 7.387 ms |
| Photo fade under blur and frost composition, p50 / p99 | 18.618 / 29.384 ms | 59.219 / 93.887 ms |
| Full video ICC LUT, SDR, p50 / max | 31.343 / 32.028 ms | 72.728 / 75.097 ms |
| Full video ICC LUT, HDR, p50 / max | 16.809 / 19.778 ms | 60.439 / 70.426 ms |
| Dense PQ backdrop composition, p50 / p95 | — | 67.026 / 68.280 ms |

| Isolated control | Median run p99 off / on, ms | Best run p99 off / on, ms | On wins |
| --- | ---: | ---: | ---: |
| Repeated backdrop detection, wide workspace switch | 4.864 / 3.807 | 3.547 / 3.558 | 5 / 8 |
| Repeated backdrop detection, wide layout with new content | 28.481 / 30.188 | 26.968 / 25.901 | 4 / 8 |
| Sole-source tile, 1080p drag | 89.908 / 122.711 | 41.773 / 41.056 | 5 / 8 |
| Sole-source tile, 1080p warm layout | 89.283 / 83.775 | 34.497 / 32.455 | 6 / 8 |
| Sole-source tile, wide drag | 121.958 / 135.652 | 106.731 / 103.760 | 4 / 7 |
| Sole-source tile, wide warm layout | 49.017 / 44.613 | 41.150 / 28.708 | 7 / 8 |
| ARGB row classification, 1080p shadow and text | 0.281 / 0.283 | 0.162 / 0.218 | 2 / 8 |
| ARGB row classification, wide shadow and text | 0.500 / 0.500 | 0.431 / 0.382 | 3 / 8 |
| Wallpaper row classification, 1080p photo fade | 5.335 / 4.331 | 3.738 / 3.722 | 6 / 8 |
| Wallpaper row classification, wide photo fade | 16.256 / 15.737 | 10.322 / 12.642 | 2 / 8 |
| Periodic client reuse, 1080p map | 19.503 / 21.031 | 16.759 / 17.053 | 3 / 8 |
| Periodic client reuse, wide warm layout | 30.941 / 35.145 | 26.405 / 25.918 | 3 / 8 |

Historical comparisons still used by the roadmap:

- `6ed332bc`, 5120×1440 float resize p99: 97.616 ms effects off, 113.028 ms on.
- `6ed332bc`, Navi 31 DMA-BUF supplement: plane planning p99 ≤ 1.30 µs at both sizes, with a render node and modeled KMS.
- `cde3900`, 5120×1440 loaded stock drag p99: 16.723 ms.
