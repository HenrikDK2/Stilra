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

Use textured outputs and clients that change their content. The [audit run data](stage2-25c06634-audit.json)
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

Historical comparisons still used by the roadmap:

- `6ed332bc`, 5120×1440 float resize p99: 97.616 ms effects off, 113.028 ms on.
- `6ed332bc`, Navi 31 DMA-BUF supplement: plane planning p99 ≤ 1.30 µs at both sizes, with a render node and modeled KMS.
- `cde3900`, 5120×1440 loaded stock drag p99: 16.723 ms.
