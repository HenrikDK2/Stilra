# Desktop cost ranking

## Stage 2 starting order

Game tails and missed frames lead. The desktop table below weights p50 by
[usage frequency](usage-profile.md). Use separate measurements for costs
with different units or workloads. Historical tails seed the order and
should be repeated on the same slot before tuning.

| Priority | Area | Starting evidence or next input |
| ---: | --- | --- |
| 1 | Fixed-refresh games | Fake KMS at 5120x1440 historically varied from 15 to 33 ms p99. Repeat with load and measure hardware input/commit-to-photon, VRR and direct scanout. |
| 2 | Float resize at 5120x1440 | Historical p99 59–102 ms against an 8.33 ms frame. Repeat stock and effects workloads. |
| 3 | Software ICC LUT composition | Historical cost 22 ms at 1920x1080. Separate composition, LUT application and staged output. |
| 4 | Swipe preview under load | Measure frame gaps with an active client. Frequency and missed-frame count pending. |
| 5 | GPU resample | Use scale-1.5 client commits and compare existing GPU/CPU paths at both sizes. |
| 6 | SDR stage speed, night-shift kernel, staging copy, submit floor | Start with the [GPU renderer](2026-12-04-s10-gpu-renderer.md) and [GPU effects](2026-12-05-s11-gpu-effects.md) measurements. Use the DMA-BUF supplement to track import and cached update tails. Exclude any verified hardware floor from the round score. |
| 7 | Panel geometry repaint and panel repaint | Geometry target 250 µs. Slider focus repaint historical p99 2.3 ms. Measure panel CPU and wakeups with the real panel. |
| 8 | Rotated wlr capture at 5120x1440 | Historical p99 1.1 ms. Repeat per buffer kind with capture enabled and compare compose with and without capture. |
| 9 | Losing sway rows | Repeat CPU per callback, PSS with one client, and key latency at 1920x1080 on matched workloads. |
| 10 | XWayland first start and key delivery | Keep cold-start and already-running key latency separate. |

Re-measure paths flagged by the [bench overfit audit](../research/2026-12-04-bench-overfit-audit.md)
before promoting their numbers to optimization targets.

## Stage 2 measured inputs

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
