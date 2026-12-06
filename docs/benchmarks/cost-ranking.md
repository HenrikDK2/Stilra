# Desktop cost ranking

## Current baseline

This checkpoint measures compositor `ffe9fecb693857086534179dcbc47052e5b5e97f` with the Stage 2 desktop, Xwayland, app and DMA-BUF fixtures. The measurement round ended after Panel. The remaining coverage and paired checks are listed below. [Current matrix checkpoint](stage2-ffe9fecb.json) [Usage profile](usage-profile.md) [Benchmark guide](README.md)

The bundle contains 1,224 current result rows across 100 Stage 2 area, size, renderer and effects combinations, plus Vulkan DMA-BUF with effects on.

Every current value uses a Ryzen 7 5800X3D, CPUs `4,12` with both SMT threads on one physical core, and one software render thread. Vulkan uses Navi 31 (`1002:744c`, `/dev/dri/renderD128`) with driver threads on the same pair. Loaded game adds two CPU spin workers on `4,12`. The fixed game clock is 120 Hz, or 8.33 ms per frame.

Latency cells show the median of session p50 / p99 in milliseconds. Standard rows use three 1,000-trial sessions. Per-batch counts in the JSON record exceptions, including 100-trial supplemental fixtures, four cold starts per session, and the separate color and fade controls. Idle counts voluntary context switches after the client maps and a 100 ms settling interval. The full idle window lasts two seconds and the short idle window lasts one second. The `ffe9fecb` release `wm` binary is 5,574,832 bytes.

| Workload | Output | Software off | Software on | Vulkan off | Vulkan on |
| --- | --- | ---: | ---: | ---: | ---: |
| Video commit to frame, native | 1920x1080 | 1.006 / 1.608 | 2.165 / 3.254 | 5.949 / 18.859 | 2.102 / 3.364 |
| Video commit to frame, native | 5120x1440 | 3.777 / 7.746 | 4.501 / 9.656 | 5.640 / 9.666 | 3.242 / 5.215 |
| Video commit to frame, scale 1.5 | 1920x1080 | 9.190 / 12.639 | 10.735 / 16.307 | 1.845 / 6.338 | 1.448 / 3.378 |
| Video commit to frame, scale 1.5 | 5120x1440 | 17.420 / 24.249 | 17.496 / 22.893 | 2.418 / 4.763 | 2.420 / 3.120 |
| Key press to client receipt | 1920x1080 | 0.027 / 0.067 | 0.051 / 0.093 | 0.026 / 0.060 | 0.025 / 0.056 |
| Key press to client receipt | 5120x1440 | 0.026 / 0.052 | 0.051 / 0.061 | 0.026 / 0.059 | 0.030 / 0.103 |
| Drag over committing tile | 1920x1080 | 0.438 / 1.135 | 49.582 / 74.021 | 0.244 / 0.340 | 0.503 / 1.178 |
| Drag over committing tile | 5120x1440 | 0.605 / 1.044 | 56.673 / 68.397 | 0.320 / 1.631 | 0.665 / 2.204 |
| Browser float resize | 1920x1080 | 16.243 / 22.827 | 22.668 / 53.449 | 23.301 / 30.457 | 24.892 / 33.167 |
| Browser float resize | 5120x1440 | 36.815 / 86.975 | 43.169 / 72.710 | 43.714 / 56.985 | 39.320 / 55.762 |
| Browser float resize, visible edge | 1920x1080 | 1.704 / 6.588 | 68.389 / 86.717 | 4.817 / 10.420 | 6.023 / 12.646 |
| Browser float resize, visible edge | 5120x1440 | 3.877 / 12.427 | 88.902 / 111.521 | 4.479 / 13.054 | 4.102 / 14.862 |
| Fixed game flip interval, loaded | 1920x1080 | 8.333 / 8.333 | — | 8.333 / 8.333 | — |
| Fixed game flip interval, loaded | 5120x1440 | 16.666 / 16.666 | — | 8.333 / 16.666 | — |
| Fixed game key to flip, loaded | 1920x1080 | 8.260 / 8.268 | — | 8.264 / 8.268 | — |
| Fixed game key to flip, loaded | 5120x1440 | 16.568 / 16.598 | — | 16.582 / 16.597 | — |
| Output share copy, SHM | 1920x1080 | 0.004 / 1.067 | 0.004 / 0.526 | 0.009 / 0.022 | 0.009 / 0.028 |
| Output share copy, SHM | 5120x1440 | 0.011 / 1.788 | 0.007 / 0.018 | 0.010 / 0.023 | 0.008 / 1.621 |
| ICC commit to frame | 1920x1080 | 20.406 / 27.033 | 26.494 / 38.245 | 3.283 / 5.339 | 2.960 / 5.040 |
| ICC commit to frame | 5120x1440 | 36.144 / 43.258 | 44.875 / 67.389 | 5.644 / 9.553 | 7.572 / 12.307 |
| Cold first frame | 1920x1080 | 70.915 / 84.672 | 64.514 / 73.784 | 104.558 / 109.639 | 91.424 / 96.547 |
| Cold first frame | 5120x1440 | 207.063 / 267.657 | 181.814 / 194.982 | 94.139 / 109.491 | 97.370 / 104.310 |
| Xwayland key to client receipt | 1920x1080 | 0.050 / 0.064 | 0.050 / 4.676 | 0.048 / 0.097 | 0.047 / 0.092 |
| Xwayland key to client receipt | 5120x1440 | 0.096 / 2.378 | 0.099 / 4.153 | 0.099 / 1.783 | 0.081 / 1.461 |
| Workspace swipe compose | 1920x1080 | 0.517 / 5.869 | 2.820 / 17.639 | 0.075 / 2.434 | 0.081 / 8.074 |
| Workspace swipe compose | 5120x1440 | 2.118 / 15.653 | 9.607 / 16.316 | 0.076 / 4.335 | 0.084 / 4.977 |
| Files viewport scroll | 1920x1080 | 0.111 / 1.789 | 0.094 / 1.133 | 0.110 / 1.520 | 0.095 / 1.377 |
| Files viewport scroll | 5120x1440 | 0.177 / 7.203 | 0.186 / 9.496 | 0.172 / 6.612 | 0.150 / 4.331 |
| Panel hover redraw, stock | 1920x1080 | 0.027 / 0.070 | 0.028 / 0.104 | 0.026 / 0.051 | 0.024 / 0.046 |
| Panel hover redraw, stock | 5120x1440 | 0.028 / 0.077 | 0.030 / 0.062 | 0.029 / 0.082 | 0.029 / 0.058 |
| DMA-BUF texture callback, fresh import | 1920x1080 | — | — | — | 8.332 / 9.242 |
| DMA-BUF texture callback, fresh import | 5120x1440 | — | — | — | 8.331 / 9.294 |
| DMA-BUF primary plane planning | 1920x1080 | — | — | — | 0.001 / 0.002 |
| DMA-BUF primary plane planning | 5120x1440 | — | — | — | 0.002 / 0.005 |

Resource counters use CPUs `4,12` with two SMT threads and one software render thread. GPU time is engine busy time. An em dash marks an unavailable counter or mode.

| Output | Renderer / effects | Compose CPU ms/frame | GPU ms/frame | Active PSS MiB | Idle PSS MiB | Idle voluntary switches |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 1920x1080 | software / off | 1.032 | — | 38.729 | 20.956 | 0.000 |
| 1920x1080 | software / on | 2.247 | — | 55.271 | 37.492 | 0.000 |
| 1920x1080 | vulkan / off | 1.722 | 0.711 | 55.986 | 38.906 | 0.000 |
| 1920x1080 | vulkan / on | 1.437 | 0.649 | 56.968 | 38.089 | 0.000 |
| 5120x1440 | software / off | 3.733 | — | 119.418 | 61.315 | 0.000 |
| 5120x1440 | software / on | 4.810 | — | 148.710 | 90.603 | 0.000 |
| 5120x1440 | vulkan / off | 4.277 | 1.338 | 123.768 | 62.155 | 0.000 |
| 5120x1440 | vulkan / on | 2.323 | 0.958 | 136.876 | 65.365 | 0.000 |

Game deadline cells show the minimum and maximum across sessions as misses / client commits arriving after the first deadline. Game uses CPUs `4,12` with two SMT threads and one software render thread. The loaded rows add two competing workers on those CPUs.

| Game case | Output | Software off | Software on | Vulkan off | Vulkan on |
| --- | --- | ---: | ---: | ---: | ---: |
| Idle cadence | 1920x1080 | 0–1 / 0–1 of 1000 | — | 0 / 0 of 1000 | — |
| Idle cadence | 5120x1440 | 4–86 / 4–81 of 1000 | — | 0–14 / 0–14 of 1000 | — |
| Loaded cadence | 1920x1080 | 0 / 0 of 1000 | — | 0 / 0 of 1000 | — |
| Loaded cadence | 5120x1440 | 261–974 / 122–971 of 1000 | — | 215–950 / 109–905 of 1000 | — |
| Idle full damage key to flip | 1920x1080 | 0–1 / 0 of 1000 | — | 0 / 0 of 1000 | — |
| Idle full damage key to flip | 5120x1440 | 0–963 / 0–955 of 1000 | — | 3–135 / 1–122 of 1000 | — |
| Loaded full damage key to flip | 1920x1080 | 0 / 0 of 1000 | — | 0 / 0 of 1000 | — |
| Loaded full damage key to flip | 5120x1440 | 599–976 / 420–961 of 1000 | — | 845–978 / 684–959 of 1000 | — |
| Loaded cell damage key to flip | 1920x1080 | 0 / 0 of 1000 | — | 0 / 0 of 1000 | — |
| Loaded cell damage key to flip | 5120x1440 | 0 / 0 of 1000 | — | 0 / 0 of 1000 | — |
| Idle cell damage key to flip | 1920x1080 | 0 / 0 of 1000 | — | 0 / 0 of 1000 | — |
| Idle cell damage key to flip | 5120x1440 | 0–8 / 0 of 1000 | — | 0 / 0 of 1000 | — |

## Remaining costs

Ranks shown are from `25c06634`. Current observations use CPUs `4,12`, both SMT threads, and one software render thread. Loaded game adds two spin workers on `4,12`. A current ranking awaits the matched revision runs and the missing game configurations.

| Prior rank | Workload | Current observation | Next measurement |
| ---: | --- | --- | --- |
| 1 | Wide fixed-refresh game cadence | Misses per 1,000 loaded trials with effects off were software 261–974 and Vulkan 215–950. | Time client preparation and compositor readiness against the same deadline. |
| 2 | Wide game key to flip, full damage under load | Misses per 1,000 loaded trials with effects off were software 599–976 and Vulkan 845–978. | Split client repaint from dispatch and fake KMS readiness. Repeat with a production swapchain. |
| 3 | Focused key delivery versus sway | Peer comparison remains at `25c06634`. | Repeat with matched stimulus and presentation mode. |
| 4 | Float drag over a committing tile | Wide software effects p99 is 68.397 ms. The 1080p p99 is 74.021 ms. | Split the effect invalidation and render spans from client commit pacing. |
| 5 | Browser float resize | Wide software p99 is 86.975 ms stock and 111.521 ms with effects at a visible edge. | Trace configure delivery, buffer allocation, and damage-to-fence at the visible edge. |
| 6 | Software fractional-scale video | Wide stock scale 1.5 p99 is 24.249 ms. Vulkan is 4.763 ms. | Measure resampling by changed pixels and buffer reuse. |
| 7 | Native-scale video composition | Wide p99 is 7.746–9.656 ms software and 5.215–9.666 ms Vulkan across effect settings. | Separate CPU submission, fence signal, and headroom against the 8.33 ms frame budget. |
| 8 | 1080p software composition CPU versus sway Pixman | Peer comparison remains at `25c06634`. | Match callback cadence and changed pixels. |
| 9 | Photo fade under blur and frost | Wide software compose is 6.754 / 15.839 ms p50 / p99. | Count backdrop rebuilds and filter cost per changed row. |
| 10 | Full-video software ICC | Wide ICC commit-to-frame p99 is 43.258 ms stock and 67.389 ms with effects. | Profile dirty output blocks through the LUT and compare device conversion. |
| — | Software workspace swipe | Wide effects compose p99 is 16.316 ms. Vulkan is 4.977 ms. | Trace swipe presentation against the frame budget. |

On the historical CPUs `3,11` with two SMT threads and one software render thread, wide key p99 was 36.3 µs for wm and 33.9 µs for sway Pixman. At 1080p with forced composition, wm used 1.172 CPU ms per callback and sway Pixman used 0.355. [Stock peers](stage2-25c06634-competitors.json) [Forced composition](stage2-25c06634-composed.json)

## Observations and remaining runs

In wide loaded runs on CPUs `4,12` with two SMT threads, two spin workers and one software render thread, the share of first-deadline misses with late client commits was 47–100% for cadence and 70–98% for full-damage key-to-flip across individual sessions. The trace also records timer targeting and whether the client committed more than one millisecond before a missed vblank. Use those spans to separate late producer work from post-commit delay.

The archived and current p99 measurements below use different CPU pairs. Both use two SMT threads and one software render thread. Compare the clean revisions on the same core before attributing the shifts. [Archived Stage 2 matrix](stage2-25c06634.json) [Archived controls](stage2-25c06634-audit.json)

| Workload | `25c06634` p99, ms, CPUs `3,11` | `ffe9fecb` p99, ms, CPUs `4,12` |
| --- | ---: | ---: |
| Wide software drag over a committing tile, effects on | 111.264 | 68.397 |
| Wide software photo fade under blur and frost | 93.887 | 15.839 |
| Wide software video, scale 1.5, effects off | 35.442 | 24.249 |
| 1080p Vulkan native-scale video, effects off | 3.915 | 18.859 |

Changes in the revision range include partial KMS damage (`d4c2f1dc`), page-flip fallback (`e70d86ec`), blur defer and prewarm (`332300e4`, `a6d4d183`), software resampling (`85d52dc1`), ICC (`b0744ab2`) and the aspect-ratio layout (`820e2949`). Use the same two-column layout for the wide paired Xwayland runs because the default layout changed.

Run the stock Vulkan DMA-BUF supplement with effects off, the game fixtures with effects on at both sizes and renderers, and the unpaced Vulkan game rows with effects off. The JSON lists 172 flagged operation rows in 58 fixtures and eight separate fade and ICC controls. Confirm each with at least eight alternating pairs per fixture or control. Trace client preparation and compositor deadline slack first, then browser resize and software effects drag.

## Method

Stage 2 uses gated seeded Wayland clients, the software and Vulkan renderers, and compositor traces inside a private sandbox. Client frame latency includes scheduling and buffer work. Vulkan record-to-fence includes device completion. DRM engine counters record aggregate busy time when exposed by the driver. CPU and wakeups cover the measured session window. PSS apportions shared pages.

Run the stock suites with `taskset -c 4,12 nix develop -c just bench-stage2 --full --area AREA --release-dir RELEASE --output REPORT`. DMA-BUF uses `--gpu-dmabuf`. Supplemental rows run the existing fixtures in the missing renderer and effects configurations. Wide Xwayland selects the two-column `master-stack` layout for the fixture's directional focus. It uses Nix Xwayland on the sandbox's store-backed `PATH` and reads the tagged key message after any unsolicited focus notification. App flow fixtures use their existing test animation settings. The GPU, last-level cache and memory bandwidth remain shared with other cores.

Each batch records its requested count, run count and binary hashes. Candidate rows flag a shift over 10% in comparable session medians for p50, p99, CPU, GPU, RSS, PSS, wakeups or game misses against the archived matrix and controls. Confirm each candidate with at least eight runs per revision on CPUs `4,12`, alternating clean old and current binaries with the same stimulus. The first full run failed to export because `git` was unavailable inside the sandbox. The replay uses the host revision and per-row checkpoints. Failed attempts and their exceptions are retained with the data.

The stock Files capture checkpointed 22 rows before the wide copy trial rejected an unchanged scroll offset. The replay targets wide copy and reuse at the original 1,000 trials per row on CPUs `4,12`, both SMT threads and one software render thread.

Each JSON row points to its `batches` entry. To use the Stage 2 gate, extract a successful stock batch with its original sample and repeat counts and normalize the machine fields to `host`, `kernel` and `cpus`.

The fullscreen game uses SHM direct scanout against fake KMS. The Vulkan DMA-BUF supplement measures device-image import and plane planning. Effects-on overlays follow the composed path, so the overlay-plane assertion rejected that case. The primary plane and both composition workloads completed with effects on. Workspace, layout and lifecycle trace supplements rejected Vulkan spans without a frame before the next operation. The stock Vulkan effects coverage and successful drag and wallpaper rows remain in the matrix.

## Measurement gaps

- wlroots frame scheduling uses render timers and presentation feedback to reason about how late rendering can start and still meet its deadline. KWin can export target and actual flip timestamps, scheduled wakeup, render start and end, and presentation mode. Stage 2's fixed-game proxy splits client preparation from fake flip timing. For composed frames, add predicted deadline, submission, fence signal and actual flip to one trace to measure deadline slack and attribute misses. [wlroots frame scheduling](https://indico.freedesktop.org/event/4/contributions/182/attachments/165/233/GSoC%202023_%20wlroots%20frame%20scheduling.pdf) [KWin render loop](https://github.com/KDE/kwin/blob/master/src/core/renderloop.cpp)
- Gamescope's DRM page-flip handler reads the kernel vblank timestamp and sequence and emits GPUVis markers. Stage 2 uses a clocked fake DRM device at fixed refresh. A real-game swapchain with compositor and DRM markers would cover client GPU queueing, hardware flip and VRR. Measure panel response separately with hardware input and an optical sensor. [Gamescope DRM backend](https://github.com/ValveSoftware/gamescope/blob/master/src/Backends/DRMBackend.cpp) [Gamescope tracing](https://github.com/ValveSoftware/gamescope/wiki/Tracing)

## Historical comparisons

The `25c06634` matrix and controls ran on CPUs `3,11`, with two SMT threads and one software render thread. The archived Stage 2 matrix records local edits. The peer comparisons remain dated to that baseline. [Stage 2 matrix](stage2-25c06634.json) [Audit](stage2-25c06634-audit.json) [Stock peers](stage2-25c06634-competitors.json) [Forced composition](stage2-25c06634-composed.json) [Later renderer comparison](2026-12-05-s2-renderer-comparison.md)
