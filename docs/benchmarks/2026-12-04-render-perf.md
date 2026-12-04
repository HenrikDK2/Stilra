# Headless software composition · 2026-12-04

At 5120×1440, fullscreen XRGB commit to submission fell to 2.31 ms p50, nonuniform translucent ARGB to 2.71 ms and idle launch map_frame to 2.31 ms. One-terminal idle PSS fell 36%. Focus improved at both sizes.

| Metric | 5120×1440 before | 5120×1440 after | 1920×1080 before | 1920×1080 after |
| --- | ---: | ---: | ---: | ---: |
| Fullscreen XRGB commit → frame p50, ms | 12.45 | 2.31 | 3.49 | 0.59 |
| XRGB paint → frame p50, ms | 3.22 | 0.91 | 0.49 | 0.21 |
| Fullscreen nonuniform ARGB commit → frame p50, ms | 33.63 | 2.71 | 9.54 | 0.80 |
| ARGB paint → frame p50, ms | 25.02 | 1.31 | 6.71 | 0.43 |
| map_frame idle p50 / p95, ms | 14.57 / 15.43 | 2.31 / 3.33 | 3.92 / 4.10 | 0.64 / 0.77 |
| map_frame load p50 / p95, ms | 13.42 / 13.99 | 1.31 / 1.79 | 3.57 / 3.84 | 0.28 / 0.34 |
| Focus send_frame idle p50 / p95 / p99, µs | 66.4 / 74.6 / 85.7 | 37.7 / 41.4 / 46.4 | 24.8 / 28.8 / 38.5 | 17.4 / 18.2 / 21.6 |
| Focus send_frame load p50 / p95 / p99, µs | 66.3 / 71.9 / 9427.4 | 37.7 / 43.7 / 97.4 | 24.9 / 38.3 / 43.5 | 17.3 / 21.6 / 28.7 |
| wm PSS idle / active, KiB | 73,397 / 109,474 | 47,096 / 95,617 | 21,729 / 31,894 | 13,922 / 28,075 |
| Active wm CPU / 512 callbacks, ms per frame | 9.96 | 1.74 | 3.38 | 0.55 |

Ryzen 7 5800X3D, private headless sessions, 120 Hz. Software timings exclude keyboard hardware, kernel input, scanout and panel response.
Release and full-frame XRGB comparison against `5daf6bc`. The initial perf recording and ARGB baseline used `3cbafd8` with the same renderer. At each size, `just bench quick` sampled resources. Separate paired runs used 5,000 focus changes and 100 foot launches per load condition. No lost samples. [Counters, percentiles and binary hashes](2026-12-04-render-perf.json)
Fullscreen timings used a gated wm-bench surface with Super+F. Temporary profiling-build trace stamps at `commit_now` and `compose` entry were joined to frame submission, discarding four warm-ups (510 samples). The ARGB variant filled the buffer with spatially varying premultiplied pixels. The stock XRGB load client uses an untouched sparse file.
The map stamp follows the shm read. The active CPU row includes two tiled clients and two CPU workers in the session, and counts only wm CPU.

## Profile and experiments

- Launch under load, 30 trials, `perf record -e cycles:u -F 799` on the profiling build. Before, 77.7% of wm user cycles sampled in compose (including ARGB blending and clears), 15.9% in libc copy, 2.8% in memset. After, libc copy led at 74.7%, compose at 9.8%. Damage and trace bookkeeping had no separately resolved hotspot. Dumps were never requested.
- The kernel accounted for 4.76 s of the original 6.20 s CPU across 512 full-damage updates. The first map incurred 574 minor and 113 major faults. The next 512 callbacks incurred two minor and zero major faults. An isolated packed read took 1.70 ms page-aligned versus 10.11 ms at a 16-byte destination offset.
- Aligning the shadow and pinning the destination with `process_vm_writev` keeps reads fault-contained. Packed rectangles use one vector. Shrink-sealed direct reads plus nonblocking `preadv2` for unsealed files still took 9.34 ms end to end on the original unaligned storage.
- Staging XRGB as well as ARGB initially increased active CPU from 5.03 to 5.46 s. Kept staging for ARGB row classification and partial updates to compressed rows. Nonuniform surfaces retain a shadow for immediate buffer release and later repaint. Eager pre-touch raised one-terminal PSS from 47,157 to 73,809 KiB.
- The compositor skips the clear beneath the first covered image and blends disjoint tiles against the known background. Fullscreen layout already hides other toplevels. Pixel flows cover moving damage, opaque and translucent overlap, every alpha value, the scalar tail and truncated shm.
- Optimization commits in order were 4d0bdd4 · a662585 · 8e2eaa0 · 84e343b · 1820b42 · caf8eaf. No changes needed from other module owners.
