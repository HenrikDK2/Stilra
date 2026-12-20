# Optimize resource use

Follow [profiling](profiling.md), [measuring](measuring.md), and the [stress loop](stress-loop.md).

Scope: `stilra-wm`, `-panel`, `-launcher`, `-notifications`, `-osd`, `-lock`, `-greeter`, `-polkit`, `-screenshot` and libraries; `stilra-files`, `-image-viewer`, `-task-manager` on request. Reduce CPU, wakeups, GPU, VRAM, RAM duplication, copies, synchronization. Measure caches.

## Desktop stress

`just stress REF` drives the desktop at one revision ([profiling](profiling.md#stress-a-branch)). `--switch A,B` alternates runs with the switches off and on. `vram.sim.*` gauges count device allocations exactly (simulated on lavapipe, unscored). [Startup](startup.md).

`input echo` drives `wm-bench surface echo`. `gauges.input_trace`: keyboard and mouse p50/p99 per stage and end to end; without a flip it ends at render submit; headless is simulated.

Pointer motion skips focus-lock scans on empty or unchanged focus. Grab delivery reuses the validated surface index.

CPU YUV imports decode the union of damaged rows. When damage overflows 64 rectangles and the cheapest insertion wastes more than the added area, `damage-neighbors` checks the 63 adjacent pairs for a cheaper merge. In a 4K fixture of 64 spaced 16 × 16 squares and a distant corner, the stored rectangles cover 16,896 pixels instead of 3,955,968 before paint coalescing.
SHM uploads retain up to eight empty pending lists and one completed in-flight vector with capacities of at most 64 records each. Staging buffers still follow their separate byte and time budgets.
In SDR, HDR encode and downscale batches, `vk-clip-viewport` sets the fixed viewport once and validates each scissor. For 32 clips this records 65 viewport, scissor and draw calls in total.
For an initialized offscreen PQ image without display overlays, `hdr-damage-area` rounds partial encode bounds outward to Vulkan render-area granularity. Direct encoding and swapchain targets keep full bounds. A 128 × 128 aligned patch declares 16,384 pixels. This measures the pass extent only.
For non-interlaced PNG downscales, `image-png-rows` keeps one packed row and four 64-bit sums per output column. Adam7, enlargements and unprofitable scratch sizes use the full decoder. Run `cargo test -p stilra-image --test png_thumbnail_alloc -- --nocapture` for one and four workers.
The thumbnail LRU uses `tile-bulk-trim` on resizes that lower the count cap to at least eight below occupancy. Sorting one recency list preserves exact victims, reducing occupied entries scanned from 123,072 to 512 when shrinking 512 entries to 128. This adds temporary key storage and sorting work.
With `files-thumb-read`, image and video workers read tile payloads outside the shared loader lock. The owner and record version must still match before recency advances. Program extraction, trim and publication remain serialized.

## Crate benchmarks

`just bench CRATE [FILTER]` compares `origin/dev` with the working tree; a change needs twice the larger spread (min 1%). Targets: `benches/NAME.rs` (`harness = false`).

Inner loops: `run_pair(name, old, new)` or `run_switch(name, "opt-switch", routine)` (feature `switches`) interleave both arms; `--head-only` runs only those. Rejected: `tools/perf/techniques.toml`.

`--counters` adds verdicts for allocations, bytes, peak bytes (`CountingAlloc`), context switches and syscalls. `vram_sim` needs `stilra_sys_vulkan::vk::register_bench_probe()`. Benches add `gpu.sim.*` via `vk::sim_counters::register_bench()` ([gauges](../reference/trace.md#gpu-sim)). `--pin auto|off|CPUS` pins; contended rounds rerun.

## Panel stress

`just bench-stress` mixed runs report panel CPU and wakeups per phase. `--quick`: a small run. `--only NAME`: `mixed`, `desktop`, `focus`, `panel`, `zerotier`, `notify` or a journey (also `contend-cpu|io|mem` load; `scale-windows|outputs|hidpi|hdr`: 60 windows, 3 outputs, scale 1.5, HDR; [stress loop](stress-loop.md)); `--smoke`: one in 10 s. `stress-batch` scores `contend-*` runs as veto metrics, `scale-*` runs by lag, plus frame pacing and input-to-photon gauges.

Mixed runs with rounds start service workloads on private buses (`--no-services` drops them): `--panel-services` (`panel-fixtures`), `--zerotier` (`stilra-fakes zerotier`) and `--notify-burst` (`stilra-notify` toasts).

Owner gauges: [trace format](../reference/trace.md).

## Simulated display

`--display sim` runs the real scheduling, deadlines and commits on a headless 120 Hz vblank clock, GPU time from a seeded model: `--gpu-model under|near|bursty|fixed:MS|counters[:SCALE]|FILE` (`pNN MS` percentiles or per-frame `MS`), `--gpu-seed N`. `stress.md` and `stress-batch` (`sim_*`) report simulated missed vblanks, judder, frame time p50/p99/p99.9 and render-start slack. `just stress REF` takes it after `--`.

## Bench fixtures

`just bench-stress --quick --fixtures DIR` records `input`, `commits`, `wakeups`, `files-tree` and `panel` streams as `DIR/NAME.fix` ([format](../../libs/support/fixtures/src/lib.rs)). `stilra_fixtures::load("commits")` reads `$STILRA_FIXTURES` or `.target/fixtures`.

Hardware-only switches `overlay-translucent-blend` (translucent surfaces on blending overlay planes) and `vrr-cursor-only` (cursor commits under VRR) stay off unless `STILRA_OPT_HW=1` until measured on owner KMS hardware.
