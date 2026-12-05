# Desktop cost ranking

## Stage 2 remeasurement

The ranked product binaries came from `25c06634`. All workloads ran on CPUs 3
and 11 in private headless or nested sessions. Software and Vulkan used the same
seeded clients. Vulkan used a render node. The fixed-refresh game used the modeled KMS
clock at 120 Hz. Physical vblank, key-to-photon, VRR and scanout remain open.
Later main changes include Vulkan SHM page release (`f350e19d`), software
wallpaper blur prewarming (`3a906471`) and SDR ICC interpolation (`b0744ab2`).
The rankings describe the measured revision.

Rank games and input first, then visible stalls during interaction, continuous
frame costs and occasional effects. The 120 Hz frame budget is 8.33 ms.
Use the [desktop usage profile](usage-profile.md)
to gauge frequency and CPU per callback and PSS for peer costs. A callback
interval includes refresh pacing. Focused key delivery
ends at the receiving client, and resize spans pointer motion to the resulting
frame, including client buffer work. The load arm fills both SMT threads of
the pinned core. The full matrix and paired peer runs hold a CPU-slot claim.
Other slots can still use the GPU and memory. The peer runs alternate order
on this shared machine, so report both median and best observed run tails.

The [Stage 2 matrix](stage2-25c06634.json) reports medians of three
1,000-sample runs. Its revision carries a dirty flag from benchmark and
documentation edits. The binary hashes identify the builds used.

| Workload at 5120×1440 | Software p50 / p99, ms | Vulkan p50 / p99, ms | Software misses per 1,000 | Vulkan misses per 1,000 |
| --- | ---: | ---: | ---: | ---: |
| Fixed-game flip interval, loaded | 16.666 / 24.999 | 16.666 / 16.666 | 748–981 | 724–920 |
| Fixed-game key to flip, loaded, full damage | 16.592 / 16.604 | 16.592 / 24.900 | 942–973 | 903–982 |
| Fixed-game flip interval, idle | 8.333 / 16.666 | 8.333 / 8.333 | 17–156 | 2–133 |
| Fixed-game key to flip, idle, full damage | 8.260 / 8.273 | 8.260 / 16.588 | 8–45 | 0–188 |
| Fixed-game key to flip, loaded, cell damage | 8.270 / 8.276 | 8.269 / 8.275 | 0–16 | 0–3 |

Across all six wide loaded cadence runs, 4,100 of 4,929 first-vblank misses
had a late client commit. Loaded full-damage input also spent 10.567 ms
software and 10.000 ms Vulkan at p50 from client key receipt to commit.
Loaded cadence at 1920×1080 missed zero first vblanks across both renderers
and all six runs. Check producer buffer work first on wide full damage, then
profile the ready-before-vblank misses in the narrow and cell-damage controls.

Eight alternating software/Vulkan pairs of 100 wide samples each confirmed
the loaded result with matched content hashes. Cadence p50 was 16.666 ms
on both sides, with 94–100 software and 97–100 Vulkan misses per 100.
The client posted 1,555 of 1,573 missed frames late. Full-damage key-to-flip
p99 was 24.912 ms software and 24.909 ms Vulkan. Best run p99 was 24.769
and 24.901 ms. Cell damage stayed at 8.271 and 8.269 ms p99, with three
misses on each renderer across 800 keys. The [pair data](stage2-25c06634-audit.json)
includes order and per-run deadline counts.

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

### Remaining costs

Frame budget is 8.33 ms. The two game rows cover related deadline failures.
Frame costs use the usage profile above and overlap with other measurements.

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

### Peer comparisons

Each peer has its own wm arm. Both arms use the same seeded video, terminal
and wallpaper buffers. A pair uses the same resolution and runs the two arms
back to back. Eight pairs alternate AB/BA. The wm arm uses software. Peers
are sway 1.12 with wlroots 0.20.2 and KWin 6.8.3. The sway GLES2 and Vulkan
rows compare deployments with different renderers. The refresh rates show
how much work each arm delivered.
The [stock peer data](stage2-25c06634-competitors.json) includes pair order,
resource counters, content hashes and renderer logs.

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

Stock sway can hand the opaque client buffer straight to its headless output.
Its renderer logs show direct scanout in every sway run in the table. Stock
Pixman mapped idle switches/s were 17.99 / 2.00 at 1080p and 8.00 / 2.00 at
wide size. Focused wide key p50 was 23.0 / 23.6 µs. wm won two of eight wide
key p99 pairs. Best run key p99 was 32.9 / 30.7 µs at wide size and 29.9 /
31.1 µs at 1080p. The wide stock Pixman PSS measurements held at 117.13 /
37.93 MiB in the best runs. Wide GLES2 and Vulkan ran below their refresh
targets during shared machine load. KWin virtual output paced at 60 Hz and
exposed no virtual keyboard to the benchmark. The peer key column is absent
for those arms.

Hyprland 0.57.2 failed to create a headless backend without a KMS device.
It also requested a shell version above that offered by the sway host.
Both wm and Hyprland ran nested under private KWin virtual outputs using
only a render node. Eight alternating pairs per size matched all content
hashes. The host limited callback cadence to 60 Hz. CPU and PSS count the
nested compositor only. The [audit run data](stage2-25c06634-audit.json)
includes individual nested runs.

| Nested size | wm / Hyprland Hz | Callback p99, ms | CPU ms/callback | Mapped PSS, MiB | Key p99, µs |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1920×1080 | 60.00 / 59.99 | 17.989 / 18.120 | 2.334 / 0.886 | 44.38 / 109.36 | 51.4 / 242.1 |
| 5120×1440 | 57.96 / 60.00 | 21.929 / 17.982 | 7.535 / 0.756 | 145.36 / 111.88 | 51.2 / 60.1 |

Best wide nested runs used 4.993 / 0.673 CPU ms per callback and reached
19.122 / 17.068 ms callback p99. Keep those rows with the 60 Hz nested
results when comparing frame budgets.

In the [forced-composition pairs](stage2-25c06634-composed.json), the 1080p Pixman row used 0.355 CPU
ms per callback versus wm at 1.172, with both near 120 Hz. The lowest runs
used 0.305 and 1.073 CPU ms per callback. Mapped PSS was close at 36.24 and
36.49 MiB. Wide wm paced faster at 119.98 versus 97.70 Hz, with callback
p99 at 10.063 versus 12.910 ms. Wide CPU per callback was 2.532 versus
2.273 ms and mapped PSS was 117.21 versus 97.01 MiB. With GLES2 at wide
size, sway paced at 123.38 Hz to wm at 109.08 Hz, with 10.835 versus
17.972 ms callback p99 and 2.078 versus 2.680 CPU ms per callback.

### Audit workloads

The [overfit audit](../research/2026-12-04-bench-overfit-audit.md) asks for
textured output and clients that change their content. The [audit run data](stage2-25c06634-audit.json)
records sample summaries and content hashes. This slice uses the
seeded photo wallpaper and fade paths, rotating SHM buffers, CSD shadow with
terminal line damage, a committing tile below the dragged window, a seeded
pointer sweep, both layout temperatures, seeded foot output, X11 uploads and
dense 10-bit PQ composition. The Stage 2 matrix also uses a resizing browser
and a seeded video plane. Solid slides and blank clients are absent from this
ranking.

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

The measured tree includes the removal of periodic client scanline reuse
(`b33492c2`) and the dense HDR row kernel (`79c6e445`). The wallpaper row
uses two seeded photos. The ARGB row includes real shadow padding and
terminal line updates. The wide dense HDR row uses textured SDR under PQ.

On the historical removal commit, eight alternating pairs of 100 wide
loaded drags over a committing tile moved p50 from 201.594 to 208.028 ms,
p99 from 243.700 to 261.356 ms, and CPU per frame from 134.423 to 143.709 ms.
Run p99 ranges spanned 14.881 ms with reuse and 34.077 ms without. This
row did not show a drag win from the removal. The historical runner
prints tail spread and medians without individual run minima.

After the peer runs, the isolated controls used the normal CPU slot on CPUs
3 and 11. Each row alternated which side ran first across eight pairs. The
modern toggles change one shortcut at `25c06634`. Historical controls build
both sides of the relevant commit. The input hashes identify the workloads.
Both sides of one wide drag pair timed out waiting for the pointer client.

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

Repeated backdrop detection had mixed tails on textured output. The wide
workspace median improved while the best runs tied. The wide layout median
regressed while the best run improved. Keep the solid-wallpaper claim scoped
to content that repeats rows. The sole-source tile improved warm layout at
both sizes. Drag had higher median tails and similar best tails.
ARGB classification showed no repeatable commit-tail win with a shadow and
changing text. Both arms of the wallpaper control used per-pixel photo fades.
The paired tails do not establish a win from classification on photos.
Periodic reuse removal helped the 1080p map tail. Wide warm layout had a
lower median after removal and similar best runs. The historical binaries
use their default software renderer. The retry omitted the newer renderer
flag after the original launch rejected it. The historical effects runner
still produced zero blur events on both sides, so there is no historical
effects redraw or fade comparison. The current effects rows above recorded
blur work.

For dense HDR, the historical kernel change moved median run p50 from
437.558 to 440.083 ms and p95 from 461.768 to 482.665 ms across eight
wide pairs. Best run p95 moved from 438.191 to 446.853 ms, with one
p95 win for the new kernel. The historical comparison did not recover
a dense-background speedup. The current wide p95 is 68.280 ms. Those
measurements span intervening changes and machine load.

X11 used three private sessions per size, one cold connection and 16 warm
maps per session, and 100 observations per key and focus row. The ICC rows
use the median of three run medians and the median of the three run maxima.
Each ICC run composes full video damage with one software render worker.
Effects interaction rows use median run percentiles over three runs of 100.
Wide effects drag p99 ranged from 105.332 to 190.308 ms. The timer ends on
the first compositor frame after motion. The underlay can also trigger a
frame. Foot launches measure key send to the first frame from the new launch.
Effects redraw and fade use 75% opacity, blur radius 24 and frost 20%. The
largest cold samples across three runs were 24.710 / 82.877 ms for redraw
and 38.793 / 174.679 ms for fade at 1080p / wide. Fade includes compose
frames that rebuilt blur. Wallpaper callback-to-commit times the client.

Eight alternating pairs of 100 scaled browser commits against `a607d0ee`
confirmed the cumulative Vulkan win at scale 1.5. Median p99 fell from
9.074 to 1.525 ms at 1080p and from 34.999 to 3.941 ms at wide size. Best
run p99 fell from 8.534 to 1.218 ms and from 30.067 to 2.855 ms. The longer
1,000-sample video run on the current binary still reached 11.347 ms p99
in one wide session. The isolated resampling trial is recorded in the
commit message for `6704f47a`.

Use the measured revision for the desktop matrix and apply the benchmark
repair for peer pairs. Run the matrix with
`taskset -c 3,11 nix develop -c just bench-stage2`.
Run stock peer pairs with `taskset -c 3,11 nix develop -c scripts/bench/bench-competitors --pairs 8`.
Set `WLR_SCENE_DISABLE_DIRECT_SCANOUT=1` for the additional Pixman and
GLES2 composition pairs. `scripts/bench/bench-effects` covers the seeded
photo fade and `scripts/bench/bench-hdr-surfaces` covers the dense PQ case.

## Historical Stage 2 baseline

Source [6ed332bc Stage 2 baseline](stage2-6ed332bc.json). Each percentile
is the median of three pinned sessions with 1,000 observations each.
Game controls come first, then rows over one 120 Hz frame, then remaining
rows. Within the latter groups, sort by p50 × usage frequency. The
scaled commit row uses the same frequency as unscaled commit as an
alternative configuration. Costs overlap and cannot be summed.

| Workload | Output | Renderer / effects | p50 ms | p99 ms (repeat range) | 8.33 ms | p50 × rate (s/h) |
| --- | --- | --- | ---: | ---: | --- | ---: |
| SHM game commit->present (CPU load) | 1920x1080 | software / off | 0.057 | 0.713 (0.070–1.990) | — | — |
| SHM game commit->present | 5120x1440 | software / off | 0.043 | 0.392 (0.043–1.740) | — | — |
| SHM game commit->present | 1920x1080 | software / off | 0.033 | 0.142 (0.068–1.158) | — | — |
| SHM game commit->present (CPU load) | 5120x1440 | software / off | 0.036 | 0.085 (0.064–0.147) | — | — |
| Client commit/frame (scale 1.5) | 5120x1440 | vulkan / off | 38.850 | 58.091 (56.401–103.693) | over | 4195.807 |
| Client commit/frame (scale 1.5) | 5120x1440 | software / off | 38.158 | 53.857 (52.741–59.739) | over | 4121.102 |
| Client commit/frame (scale 1.5) | 1920x1080 | software / off | 11.440 | 27.417 (13.302–33.139) | over | 1235.552 |
| Client commit/frame (scale 1.5) | 1920x1080 | vulkan / off | 11.184 | 17.957 (15.696–32.202) | over | 1207.838 |
| Client commit/frame | 5120x1440 | software / on | 6.256 | 22.534 (21.480–24.097) | over | 675.599 |
| Client commit/frame | 5120x1440 | vulkan / on | 5.701 | 15.309 (14.724–15.498) | over | 615.719 |
| Client commit/frame | 5120x1440 | vulkan / off | 5.424 | 12.075 (6.571–17.364) | over | 585.748 |
| Float resize | 5120x1440 | software / on | 57.586 | 113.028 (107.612–114.279) | over | 20.731 |
| Float resize | 5120x1440 | software / off | 53.330 | 97.616 (87.021–106.477) | over | 19.199 |
| Float resize | 1920x1080 | software / on | 17.623 | 36.098 (28.566–43.365) | over | 6.344 |
| Float resize | 1920x1080 | software / off | 17.495 | 37.292 (34.625–57.500) | over | 6.298 |
| Client commit/frame | 1920x1080 | vulkan / off | 2.488 | 4.355 (3.611–7.866) | — | 268.685 |
| Client commit/frame | 5120x1440 | software / off | 2.118 | 3.900 (2.739–7.593) | — | 228.784 |
| Client commit/frame | 1920x1080 | vulkan / on | 2.024 | 2.787 (2.607–7.888) | — | 218.559 |
| Client commit/frame | 1920x1080 | software / on | 1.695 | 2.713 (2.575–8.665) | — | 183.054 |
| Client commit/frame | 1920x1080 | software / off | 0.824 | 1.310 (1.138–4.141) | — | 88.979 |
| Key press | 1920x1080 | software / off | 0.021 | 0.028 (0.026–0.089) | — | 0.128 |
| Key press | 5120x1440 | software / off | 0.018 | 0.029 (0.028–0.029) | — | 0.109 |

## Stage 2 GPU DMA-BUF supplement

The [render-node run](stage2-6ed332bc-gpu-dmabuf.json) used a Navi 31 GPU with CPUs
2, 3, 10 and 11. GPU load from other users of the device was uncontrolled.
Each percentile is the median across three 1,000-sample sessions. Max is the
largest sample across sessions. CPU and DRM engine time are median session
totals divided by 1,000. All values are in µs.

| Workload | Output | p50 | p95 | p99 | Max | CPU/frame | GPU/frame |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Fresh texture step to callback | 1920x1080 | 8331.91 | 8343.80 | 8353.60 | 9539.87 | 273.30 | 85.48 |
| Cached texture 25% update step to callback | 1920x1080 | 8331.75 | 8355.32 | 8701.99 | 14237.16 | 117.67 | 136.15 |
| Primary plane planner | 1920x1080 | 0.68 | 0.93 | 0.99 | 3.29 | 107.64 | 205.33 |
| Overlay plane planner | 1920x1080 | 0.99 | 1.14 | 1.30 | 10.10 | 106.24 | 153.48 |
| Fresh texture step to callback | 5120x1440 | 8332.08 | 8342.89 | 8350.54 | 9560.21 | 277.15 | 299.47 |
| Cached texture 25% update step to callback | 5120x1440 | 8332.03 | 8344.34 | 8354.81 | 13068.54 | 133.87 | 196.00 |
| Primary plane planner | 5120x1440 | 0.71 | 0.83 | 0.97 | 3.61 | 111.82 | 376.91 |
| Overlay plane planner | 5120x1440 | 0.91 | 1.10 | 1.28 | 6.16 | 101.78 | 274.14 |

Planner p99 stays at or below 1.30 µs across both sizes and paths.
The callback rows include 120 Hz pacing. GPU recording-to-fence percentiles
in the report help distinguish compositor work from callback wait. Plane
rows time planning only, with CPU and GPU columns covering the whole frame.
Keep these out of the usage-weighted desktop totals until the workloads
have measured frequencies. Physical scanout and input-to-photon remain
owner hardware measurements.

## Historical desktop matrix

quiet machine, no agents running, 367d63a

Source [2026-12-04-6ed332bc-1920x1080-desktop.json](2026-12-04-6ed332bc-1920x1080-desktop.json). Three independent runs per row. Costs are medians of run percentiles. Spread is maximum minus minimum run p99, in the cost unit. Cold max is the worst of the first five qualifying frames across the three fixed-effects runs.

Frame-budget and stall overrides lead. Within each group, sort by p50 × frequency. Stall threshold 50 ms. Switches and PSS have separate units and follow timed costs. Configurations are alternatives. Latency spans overlap.

The stock drag keeps its loaded-baseline override (p99 16.723 ms, cde3900) when fresh runs meet the budget. The row's costs come from the fresh runs.

Competitor source [2026-12-04-competitors.json](2026-12-04-competitors.json). Compare median key p50, static-client PSS and wakeups, and active CPU at a requested 120 Hz. Historical synthetic desktop runs lack a beats-best flag.

| Operation · output · effects · HDR | Cost p50 | p95 | p99 | Frequency/h | Weighted impact | Override flag | Owner module | p99 spread | Cold max (ms) | Best competitor | Beats best? |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- | ---: | ---: | --- | --- |
| Output-sized stock drag · 5120x1440 · off | 1.0914 ms | 1.1162 | 1.1795 | 720 | 0.78581 s/h | 120 Hz miss (loaded baseline) | compositor/drag | 0.0747 | — | n/a | n/a |
| Client commit/frame · 5120x1440 · on | 2.7417 ms | 3.1206 | 4.1952 | 108000 | 296.10824 s/h | — | compositor/render | 3.4700 | — | n/a | n/a |
| CPU under 120 Hz client · 5120x1440 · on | 240.6355 ms CPU/s | 241.7092 | 241.7092 | 900 | 216.57192 s/h | continuous | compositor/render | 5.7773 | — | n/a | n/a |
| Effects redraw · 5120x1440 · 75%/24/20% | 1.7057 ms | 2.1186 | 2.4708 | 108000 | 184.21463 s/h | — | compositor/render | 1.3282 | 5.8675 | n/a | n/a |
| Client commit/frame · 5120x1440 · off | 1.0298 ms | 1.0973 | 1.1536 | 108000 | 111.21775 s/h | — | compositor/render | 0.0579 | — | n/a | n/a |
| CPU under 120 Hz client · 5120x1440 · off | 112.3475 ms CPU/s | 113.7624 | 113.7624 | 900 | 101.11279 s/h | continuous | compositor/render | 2.0352 | — | sway-pixman 4.5658 ms CPU/s | n/a |
| Client commit/frame · 1920x1080 · on | 0.7988 ms | 0.8311 | 0.8661 | 108000 | 86.27018 s/h | — | compositor/render | 0.0321 | — | n/a | n/a |
| CPU under 120 Hz client · 1920x1080 · on | 86.0230 ms CPU/s | 86.7989 | 86.7989 | 900 | 77.42069 s/h | continuous | compositor/render | 0.6792 | — | n/a | n/a |
| Effects redraw · 1920x1080 · 75%/24/20% | 0.4361 ms | 0.4508 | 0.4629 | 108000 | 47.10074 s/h | — | compositor/render | 0.1582 | 1.3285 | n/a | n/a |
| Client commit/frame · 1920x1080 · off | 0.3742 ms | 0.4405 | 0.4869 | 108000 | 40.41349 s/h | — | compositor/render | 0.0869 | — | n/a | n/a |
| CPU under 120 Hz client · 1920x1080 · off | 42.7426 ms CPU/s | 43.0393 | 43.0393 | 900 | 38.46836 s/h | continuous | compositor/render | 0.6020 | — | sway-pixman 4.4322 ms CPU/s | n/a |
| Pointer motion · 5120x1440 · off | 0.0282 ms | 0.0315 | 0.0358 | 90000 | 2.53530 s/h | — | compositor/pointer | 0.0048 | — | n/a | n/a |
| Pointer motion · 1920x1080 · on | 0.0280 ms | 0.0296 | 0.0338 | 90000 | 2.52369 s/h | — | compositor/pointer | 0.0031 | — | n/a | n/a |
| Pointer motion · 1920x1080 · off | 0.0263 ms | 0.0299 | 0.0423 | 90000 | 2.36700 s/h | — | compositor/pointer | 0.0106 | — | n/a | n/a |
| Pointer motion · 5120x1440 · on | 0.0262 ms | 0.0323 | 0.0401 | 90000 | 2.35980 s/h | — | compositor/pointer | 0.0052 | — | n/a | n/a |
| Float drag over tile · 5120x1440 · on | 1.8039 ms | 1.8309 | 1.8704 | 720 | 1.29882 s/h | — | compositor/drag | 0.0454 | — | n/a | n/a |
| Effects wallpaper fade · 5120x1440 · 75%/24/20% | 2.4254 ms | 2.7140 | 3.2597 | 480 | 1.16419 s/h | — | wallpaper + compositor/render | 0.3440 | 6.7324 | n/a | n/a |
| Float drag · 5120x1440 · off | 1.0872 ms | 1.1148 | 1.1686 | 720 | 0.78275 s/h | — | compositor/drag | 0.0329 | — | n/a | n/a |
| Float drag · 5120x1440 · on | 0.8226 ms | 0.8704 | 0.9967 | 720 | 0.59224 s/h | — | compositor/drag | 0.0971 | — | n/a | n/a |
| Float drag over tile · 1920x1080 · on | 0.5597 ms | 0.5893 | 0.6857 | 720 | 0.40301 s/h | — | compositor/drag | 0.1023 | — | n/a | n/a |
| Float resize at visible edge · 5120x1440 · on | 1.0542 ms | 1.9778 | 2.0874 | 360 | 0.37952 s/h | — | compositor/drag | 0.1998 | — | n/a | n/a |
| Float resize · 5120x1440 · on | 1.0336 ms | 1.6548 | 1.7220 | 360 | 0.37211 s/h | — | compositor/drag | 0.0895 | — | n/a | n/a |
| Wallpaper transition frame · 5120x1440 · off | 0.6730 ms | 1.0070 | 1.0390 | 480 | 0.32304 s/h | — | wallpaper + compositor/render | 0.0290 | — | n/a | n/a |
| Wallpaper transition frame · 5120x1440 · on | 0.6530 ms | 1.0020 | 1.0300 | 480 | 0.31344 s/h | — | wallpaper + compositor/render | 0.0140 | — | n/a | n/a |
| Float drag · 1920x1080 · off | 0.3564 ms | 0.3706 | 0.3786 | 720 | 0.25659 s/h | — | compositor/drag | 0.0194 | — | n/a | n/a |
| Effects wallpaper fade · 1920x1080 · 75%/24/20% | 0.5132 ms | 0.7559 | 0.8187 | 480 | 0.24634 s/h | — | wallpaper + compositor/render | 0.2669 | 1.3968 | n/a | n/a |
| Float drag over tile · 5120x1440 · off | 0.2833 ms | 0.2977 | 0.3022 | 720 | 0.20399 s/h | — | compositor/drag | 0.0261 | — | n/a | n/a |
| Float drag · 1920x1080 · on | 0.2338 ms | 0.2574 | 0.2930 | 720 | 0.16832 s/h | — | compositor/drag | 0.0049 | — | n/a | n/a |
| Float resize at visible edge · 1920x1080 · on | 0.3782 ms | 0.6194 | 0.7206 | 360 | 0.13616 s/h | — | compositor/drag | 0.0391 | — | n/a | n/a |
| Wallpaper transition frame · 1920x1080 · off | 0.2350 ms | 0.3420 | 0.3530 | 480 | 0.11280 s/h | — | wallpaper + compositor/render | 0.0050 | — | n/a | n/a |
| Wallpaper transition frame · 1920x1080 · on | 0.2350 ms | 0.3390 | 0.3510 | 480 | 0.11280 s/h | — | wallpaper + compositor/render | 0.0270 | — | n/a | n/a |
| Float resize · 1920x1080 · on | 0.3010 ms | 0.4709 | 0.5072 | 360 | 0.10835 s/h | — | compositor/drag | 0.1101 | — | n/a | n/a |
| Key press · 5120x1440 · on | 0.0135 ms | 0.0183 | 0.0204 | 6000 | 0.08124 s/h | — | compositor/input | 0.0052 | — | n/a | n/a |
| Key press · 1920x1080 · off | 0.0132 ms | 0.0175 | 0.0244 | 6000 | 0.07945 s/h | — | compositor/input | 0.0090 | — | sway-pixman 0.0138 ms | n/a |
| Key press · 1920x1080 · on | 0.0131 ms | 0.0150 | 0.0201 | 6000 | 0.07872 s/h | — | compositor/input | 0.0041 | — | n/a | n/a |
| Key press · 5120x1440 · off | 0.0130 ms | 0.0152 | 0.0182 | 6000 | 0.07783 s/h | — | compositor/input | 0.0062 | — | sway-pixman 0.0139 ms | n/a |
| Float drag over tile · 1920x1080 · off | 0.0904 ms | 0.0960 | 0.0994 | 720 | 0.06510 s/h | — | compositor/drag | 0.0077 | — | n/a | n/a |
| Workspace switch · 5120x1440 · off | 1.0846 ms | 1.1568 | 1.2047 | 60 | 0.06508 s/h | — | compositor/commands | 0.0600 | — | n/a | n/a |
| Workspace switch · 5120x1440 · on | 0.8327 ms | 0.8411 | 0.8533 | 60 | 0.04996 s/h | — | compositor/commands | 0.1131 | — | n/a | n/a |
| Window map · 5120x1440 · off | 2.2260 ms | 2.4389 | 2.4774 | 12 | 0.02671 s/h | — | compositor/state/commit | 0.2313 | — | n/a | n/a |
| Window map · 5120x1440 · on | 2.1408 ms | 2.4144 | 2.5279 | 12 | 0.02569 s/h | — | compositor/state/commit | 0.2403 | — | n/a | n/a |
| Window unmap · 5120x1440 · off | 1.5557 ms | 1.6531 | 1.7142 | 12 | 0.01867 s/h | — | compositor/state/lifecycle | 0.1007 | — | n/a | n/a |
| Workspace switch · 1920x1080 · off | 0.3041 ms | 0.3151 | 0.3333 | 60 | 0.01825 s/h | — | compositor/commands | 0.0114 | — | n/a | n/a |
| Window unmap · 5120x1440 · on | 1.2347 ms | 1.3474 | 1.3935 | 12 | 0.01482 s/h | — | compositor/state/lifecycle | 0.0458 | — | n/a | n/a |
| Workspace switch · 1920x1080 · on | 0.2392 ms | 0.2732 | 0.3075 | 60 | 0.01435 s/h | — | compositor/commands | 0.0124 | — | n/a | n/a |
| Layout change · 5120x1440 · off | 2.3909 ms | 2.5368 | 2.5975 | 6 | 0.01435 s/h | — | wm-core/layout | 0.0275 | — | n/a | n/a |
| Layout change · 5120x1440 · on | 1.8832 ms | 2.0114 | 2.0609 | 6 | 0.01130 s/h | — | wm-core/layout | 0.0456 | — | n/a | n/a |
| Float resize · 5120x1440 · off | 0.0272 ms | 0.0345 | 0.0451 | 360 | 0.00978 s/h | — | compositor/drag | 0.0702 | — | n/a | n/a |
| Float resize at visible edge · 5120x1440 · off | 0.0222 ms | 0.0246 | 0.0321 | 360 | 0.00798 s/h | — | compositor/drag | 0.0084 | — | n/a | n/a |
| Focus change · 5120x1440 · on | 0.0439 ms | 0.0547 | 0.0638 | 180 | 0.00790 s/h | — | compositor/input | 0.0188 | — | n/a | n/a |
| Focus change · 5120x1440 · off | 0.0434 ms | 0.0516 | 0.0703 | 180 | 0.00782 s/h | — | compositor/input | 0.0095 | — | n/a | n/a |
| Window map · 1920x1080 · off | 0.5671 ms | 0.5959 | 0.6114 | 12 | 0.00681 s/h | — | compositor/state/commit | 0.0178 | — | n/a | n/a |
| Window map · 1920x1080 · on | 0.5028 ms | 0.5812 | 0.6111 | 12 | 0.00603 s/h | — | compositor/state/commit | 0.0381 | — | n/a | n/a |
| Window unmap · 1920x1080 · off | 0.4383 ms | 0.4616 | 0.4781 | 12 | 0.00526 s/h | — | compositor/state/lifecycle | 0.0219 | — | n/a | n/a |
| Float resize · 1920x1080 · off | 0.0135 ms | 0.0162 | 0.0196 | 360 | 0.00485 s/h | — | compositor/drag | 0.0087 | — | n/a | n/a |
| Float resize at visible edge · 1920x1080 · off | 0.0128 ms | 0.0148 | 0.0224 | 360 | 0.00462 s/h | — | compositor/drag | 0.0175 | — | n/a | n/a |
| Window unmap · 1920x1080 · on | 0.3744 ms | 0.4454 | 0.4605 | 12 | 0.00449 s/h | — | compositor/state/lifecycle | 0.0142 | — | n/a | n/a |
| Layout change · 1920x1080 · off | 0.7430 ms | 0.7954 | 0.8220 | 6 | 0.00446 s/h | — | wm-core/layout | 0.0117 | — | n/a | n/a |
| Layout change · 1920x1080 · on | 0.6935 ms | 0.7886 | 0.8090 | 6 | 0.00416 s/h | — | wm-core/layout | 0.0083 | — | n/a | n/a |
| Focus change · 1920x1080 · on | 0.0198 ms | 0.0291 | 0.0346 | 180 | 0.00356 s/h | — | compositor/input | 0.0026 | — | n/a | n/a |
| Focus change · 1920x1080 · off | 0.0179 ms | 0.0193 | 0.0282 | 180 | 0.00322 s/h | — | compositor/input | 0.0147 | — | n/a | n/a |
| Autostart · 5120x1440 · off | 2.1193 ms | 2.1857 | 2.2366 | 0.5 | 0.00106 s/h | — | compositor/autostart | 0.0948 | — | n/a | n/a |
| Startup · 5120x1440 · off | 8.0666 ms | 8.4611 | 8.5888 | 0.125 | 0.00101 s/h | — | compositor/main | 0.0858 | — | n/a | n/a |
| Startup · 5120x1440 · on | 7.8811 ms | 8.3404 | 8.4944 | 0.125 | 0.00099 s/h | — | compositor/main | 0.1951 | — | n/a | n/a |
| Autostart · 5120x1440 · on | 1.9254 ms | 2.0602 | 2.1090 | 0.5 | 0.00096 s/h | — | compositor/autostart | 0.1056 | — | n/a | n/a |
| Startup · 1920x1080 · on | 5.9205 ms | 6.2208 | 6.3259 | 0.125 | 0.00074 s/h | — | compositor/main | 0.0647 | — | n/a | n/a |
| Startup · 1920x1080 · off | 5.8883 ms | 6.2193 | 6.2972 | 0.125 | 0.00074 s/h | — | compositor/main | 0.0771 | — | n/a | n/a |
| Autostart · 1920x1080 · off | 1.2546 ms | 1.3208 | 1.3980 | 0.5 | 0.00063 s/h | — | compositor/autostart | 0.1094 | — | n/a | n/a |
| Autostart · 1920x1080 · on | 1.2304 ms | 1.3181 | 1.3329 | 0.5 | 0.00062 s/h | — | compositor/autostart | 0.0067 | — | n/a | n/a |
| Config reload · 5120x1440 · off | 1.1184 ms | 1.1740 | 1.2044 | 0.25 | 0.00028 s/h | — | compositor/config | 0.0319 | — | n/a | n/a |
| Config reload · 5120x1440 · on | 0.8641 ms | 0.8936 | 0.9604 | 0.25 | 0.00022 s/h | — | compositor/config | 0.0885 | — | n/a | n/a |
| Config reload · 1920x1080 · off | 0.3043 ms | 0.3260 | 0.3684 | 0.25 | 0.00008 s/h | — | compositor/config | 0.0298 | — | n/a | n/a |
| Config reload · 1920x1080 · on | 0.2693 ms | 0.2775 | 0.3253 | 0.25 | 0.00007 s/h | — | compositor/config | 0.0558 | — | n/a | n/a |
| Idle wakeups · 1920x1080 · off | 0.0000 switch/s | 0.0000 | 0.0000 | 900 | 0.00000 switch/h | continuous | compositor/main | 0.0000 | — | sway-gles2 1.9971 switch/s | n/a |
| Idle wakeups · 1920x1080 · on | 0.0000 switch/s | 0.0000 | 0.0000 | 900 | 0.00000 switch/h | continuous | compositor/main | 0.0000 | — | n/a | n/a |
| Idle wakeups · 5120x1440 · off | 0.0000 switch/s | 0.0000 | 0.0000 | 900 | 0.00000 switch/h | continuous | compositor/main | 0.0000 | — | sway-gles2 1.9887 switch/s | n/a |
| Idle wakeups · 5120x1440 · on | 0.0000 switch/s | 0.0000 | 0.0000 | 900 | 0.00000 switch/h | continuous | compositor/main | 0.0000 | — | n/a | n/a |
| PSS · 5120x1440 · on | 86.9023 MiB | 86.9023 | 86.9023 | 3600 | 86.90234 MiB·h/h | continuous | compositor | 0.0000 | — | n/a | n/a |
| PSS · 5120x1440 · off | 86.5713 MiB | 86.5713 | 86.5713 | 3600 | 86.57129 MiB·h/h | continuous | compositor | 0.0000 | — | sway-pixman 36.0693 MiB | n/a |
| PSS · 1920x1080 · on | 26.1338 MiB | 26.1338 | 26.1338 | 3600 | 26.13379 MiB·h/h | continuous | compositor | 0.0000 | — | n/a | n/a |
| PSS · 1920x1080 · off | 26.0400 MiB | 26.0400 | 26.0400 | 3600 | 26.04004 MiB·h/h | continuous | compositor | 0.0000 | — | sway-pixman 15.8232 MiB | n/a |
