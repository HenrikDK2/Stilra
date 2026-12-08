# Performance audit 2026-12-08 (cut short)

The lead stopped this audit during the sweep so that workers can start now. Numbers come from the sweep only: 5120x1440, 3 sessions × 2 runs per row, parallel lanes, no solo confirmation. Treat every number as a starting point; each worker confirms its baseline with paired base-vs-candidate runs on its own machine before changing code.

- Base: `755395253ca8b5b67f3822e63b23d6cbca1f907f`. Bench rows: `just bench-stage2 --full --size 5120x1440 --area <area>`.
- Pairing: build the base and the candidate on the same machine, alternate at least 8 pairs, gate with `just bench-gate`. Cloud VMs have no GPU: brief C pairs Vulkan rows on lavapipe for host-side costs (see [renderers](../performance-audit.md#measurement-catalogue)); RADV GPU-time confirmation follows on the owner's host.
- Budget: 8.33 ms per frame at 120 Hz.

## Ranked candidates

| # | Candidate | Cell | Sweep number | Profile hint |
| --- | --- | --- | --- | --- |
| 1 | Software ICC and HDR ICC transform per frame | color, software | 26.7 ms/frame ICC, 171.5 ms HDR ICC (n=9) | memmove 29% |
| 2 | Floating window resize | resize, all renderers | p99 41.2–53.1 ms, p50 28.8–37.2 ms (n=6) | memmove 17%, `process_vm_writev` 3% |
| 3 | Fixed-rate game drops to 60 Hz under CPU load | game, both renderers | flip interval p50 16.7 ms (n=6) | trace first |
| 4 | Files scroll, input to present | files, software | p99 22.8 ms, p50 14.4 ms (n=6) | not profiled |
| 5 | Floating drag over tiles, effects on | effects, software | p99 15.2 ms (n=6) | `load_backdrop` 9.7%, cache tile 7.7% |
| 6 | Vulkan SHM upload copies rows into staging | compose and video, Vulkan | compose CPU 2.14 ms vs 1.65 ms software | `Staging::write_row` 16–20% of wm |
| 7 | Vulkan idle memory | idle | PSS 139 MB Vulkan vs 63 MB software | trace first |
| 8 | wm Vulkan startup | startup | first frame 27 ms (1080p, partial) | ICD scan 34%, pipeline compile 28% |
| 9 | Workspace swipe compose memmove | swipe | compose p99 3.3 ms software, 1.7 ms Vulkan | memmove 99.6% |
| 10 | SHM import damage copy | churn | not measured | `Buffer::copy_damage` 14.6% |
| 11 | Blur tile cache and backdrop blend | effects, blur | client commit p99 8.33 ms software | cache tile 14.9%, `opacity::blend` 7.3% |
| 12 | Files cold thumbnail decode | files | p99 13.5 ms (n=6) | trace first |
| 13 | HDR ICC on Vulkan | color, Vulkan | commit p99 16.3 ms, GPU 3.8 ms | trace first |
| 14 | Software video with effects on | video, software | compose 4.04 ms on vs 1.71 ms off | `load_backdrop` 5.3% |

## Unconfirmed

- wm did not exit after 1000 output replugs in the multimonitor bench (possible hang).
- XWayland bench leaks file descriptors in `scripts/bench/bench_session.py`.
- `bench-input` relative and drag devices hang waiting for the client line.
- Startup bench times out after 10 s waiting for the portal and PipeWire.
- Churn bench times out waiting for the Files menu at 5120x1440.
- `mpris-events` example aborts with SIGABRT in the components bench.

## Skipped

Everything not listed above: no solo runs, heaptrack, strace, Wayland or D-Bus counts, growth session, journeys or build timings were finished.

## Worker briefs

Each brief owns disjoint paths. Entry points marked "trace first" need the first wasteful step found before editing.

- **A. Colour management** (#1, #13). Paths: `libs/toolkit/color/`, `packages/wm/wm/src/render/{output_color,sdr_output,hdr_icc}.rs`. Rows: `--area color`. Start: why a per-frame transform copies whole frames (memmove 29%); cache or LUT the transform and apply it to damage only. Earlier LUT trials lost three times (roadmap); read their commits first.
- **B. Software effects** (#5, #11, #14). Paths: `packages/wm/wm/src/render/effects/`, `libs/platform/sys/src/opacity.rs`. Rows: `--area effects`, `--area video`. Start: `opacity.rs::load_backdrop`, `effects/cache/build.rs::tile`, `effects/backdrop.rs::tile`; reuse backdrop and blur tiles across frames when the source is unchanged.
- **C. Vulkan renderer** (#6, #7, #8). Paths: `libs/platform/sys/src/vk/`, `packages/wm/wm/src/render/gpu/`, plus the lavapipe fallback in `scripts/bench/bench_stage2.py::measure_gpu`. Without a render node, pair on lavapipe. Rows: `--area compose|video|energy-idle|startup` on Vulkan. Start: `vk/staging.rs::write_row` (copy straight from SHM, or import it); idle PSS (trace first); instance and pipeline cache at startup.
- **D. Window motion and SHM import** (#2, #9, #10). Paths: `packages/wm/wm/src/handlers/surface/shm.rs`, the resize and swipe paths in `packages/wm/wm/src/` outside `render/effects` and `render/gpu` (trace first). Rows: `--area resize|swipe|churn`. Start: `shm.rs::copy_damage`; find which memmove dominates resize and swipe and remove whole-buffer copies.
- **E. Files** (#4, #12). Paths: `packages/files/`. Rows: `--area files`. Start: profile the scroll path from input to present (trace first) and the cold thumbnail decode.
- **F. Frame pacing under load** (#3). Paths: wm frame scheduling (trace first; coordinate with D before editing shared files). Rows: `--area game` loaded rows.
- **Journey speed** and the unconfirmed bench hangs: owner `scripts/journey/`, `scripts/bench/`, `scripts/dev/sandbox`. Fix the bench hangs above first so later audits finish.

Stop rule for each brief: when the list is exhausted or a gain falls below the row's run-to-run spread, report and stop.
