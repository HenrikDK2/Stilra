# Optimize resource use

Measure CPU, wakeups, GPU, memory, copies and synchronization. See [measuring](measuring.md), [profiling](profiling.md) and [stress loop](stress-loop.md).

Scope includes `stilra-wm`, `-panel`, `-launcher`, `-notifications`, `-osd`, `-lock`, `-greeter`, `-polkit`, `-screenshot` and libraries. `stilra-files`, `-image-viewer` and `-task-manager` on request.

## Desktop stress

[Branch stress](profiling.md#stress-a-branch) and [startup](startup.md). `--switch A,B` alternates off/on. `vram.sim.*` counts unscored simulated allocations. `input echo` drives `wm-bench surface echo` (one commit per event via backpressure). Scaled damage rounds outward; direct sharing requires confirmed copy. `gauges.input_trace` reports keyboard/mouse p50/p99 through last stage; only simulated traces may end at submission. Compare distinct GPU clocks with matched frame counts; slow frames may share readings. Collector scans cache at capture boundaries.

`just build` excludes tool fixtures.

## Crate benchmarks

`just bench CRATE [FILTER]` compares `origin/dev` to HEAD. Effects need 2× larger spread (min 1%). Use `benches/NAME.rs` (`harness = false`).

- `run_pair` and `run_switch` (feature `switches`) interleave arms; `--head-only` runs head.
- `--counters` scores allocations, bytes, peaks (`CountingAlloc`), context switches, syscalls.
- `vram_sim` needs `stilra_sys_vulkan::vk::register_bench_probe()`; `gpu.sim.*` ([gauges](../reference/trace.md#gpu-sim)) needs `vk::sim_counters::register_bench()`.
- `--pin auto|off|CPUS` sets affinity; contended rounds rerun.

Rejected techniques live in `tools/perf/techniques.toml`.

## Panel stress

`just bench-stress` reports panel CPU/wakeups per phase. `--quick` shrinks; `--smoke` runs ~10 s. `--only NAME` selects `mixed`, `desktop`, `focus`, `panel`, `zerotier`, `notify`, journeys, `contend-cpu|io|mem` or `scale-windows|outputs|hidpi|hdr` (60 windows, 3 outputs, 1.5 scale, HDR). `stress-batch` uses contention vetoes, scaling lag, frame pacing and input-to-photon. Single-factor controls run all-off; ABBA requires four runs; nonpositive gauges use absolute diffs.

Mixed uses private buses for `--panel-services`, `--zerotier` and `--notify-burst` (`--no-services` omits).

## Simulated display

`--display sim` (`just stress REF -- --display sim`) runs real scheduling, deadlines and commits on headless 120 Hz vblank. Seeded GPU time uses `--gpu-model under|near|bursty|fixed:MS|counters[:SCALE]|FILE` (`pNN MS` or per-frame `MS`) and `--gpu-seed N`. `stress.md` and `stress-batch` (`sim_*`) report missed vblanks, judder, p50/p99/p99.9 frame times and render-start slack.

## Bench fixtures

`just bench-stress --quick --fixtures DIR` writes `input`, `commits`, `wakeups`, `files-tree` and `panel` to [`DIR/NAME.fix`](../../libs/support/fixtures/src/lib.rs). `stilra_fixtures::load("commits")` reads `$STILRA_FIXTURES` or `.target/fixtures`.

## Hardware checks

HDR journeys need render node and dma-buf. Frame callbacks mark `mapped`; first-commit feedback reports presentation separately. Luminance is unmeasured; reuse buffers only on release. WM unpins `layer:wallpaper` SHM, drops idle `row_scratch`, bounds unheld DMA-BUF imports (LRU/idle), caches scene `Placement`, amortizes GPU timestamps, skips client `/proc/PID/task` walks.

`overlay-translucent-blend` and `vrr-cursor-only` stay off unless `STILRA_OPT_HW=1`.

- Wakeups: `STAGING_IDLE` backoff (1 s cap, 100 ms idle), 250 ms `SHM_HOLD`, 10 Hz notification bar, quiet wakes skip `before_draw`/`flush_clients`.
