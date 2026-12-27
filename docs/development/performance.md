# Optimize resource use

Measure CPU, wakeups, GPU, memory, copies and synchronization. See [measuring](measuring.md), [profiling](profiling.md) and [stress loop](stress-loop.md).

Scope includes `stilra-wm`, `-panel`, `-launcher`, `-notifications`, `-osd`, `-lock`, `-greeter`, `-polkit`, `-screenshot` and libraries. `stilra-files`, `-image-viewer` and `-task-manager` on request.

## Desktop stress

[Branch stress](profiling.md#stress-a-branch) and [startup](startup.md). `--switch A,B` alternates off/on. `vram.sim.*` counts unscored simulated allocations. `input echo` drives `wm-bench surface echo`, queuing one commit per event via backpressure. Scaled damage rounds outwards. Direct sharing requires a confirmed copy. `gauges.input_trace` reports keyboard/mouse p50/p99 through the last observed stage. Only simulated traces may end at submit without flip. Compare distinct GPU clock readings with matched frame counts; slow frames can share neighbor readings. Collector scans cache at capture boundaries.

`just build` excludes tool fixtures.

## Crate benchmarks

`just bench CRATE [FILTER]` compares `origin/dev` against your tree. Effects need twice the larger spread (min 1%). Use `benches/NAME.rs` (`harness = false`).

- `run_pair(name, old, new)` and `run_switch(name, "opt-switch", routine)` (feature `switches`) interleave arms. `--head-only` runs head.
- `--counters` scores allocations, bytes, peaks (`CountingAlloc`), context switches and syscalls.
- `vram_sim` needs `stilra_sys_vulkan::vk::register_bench_probe()`; `gpu.sim.*` ([gauges](../reference/trace.md#gpu-sim)) needs `vk::sim_counters::register_bench()`.
- `--pin auto|off|CPUS` sets affinity. Contended rounds rerun.

Rejected techniques live in `tools/perf/techniques.toml`.

## Panel stress

`just bench-stress` reports panel CPU/wakeups per phase. `--quick` shrinks; `--smoke` runs ~10 s. `--only NAME` selects `mixed`, `desktop`, `focus`, `panel`, `zerotier`, `notify`, journeys, `contend-cpu|io|mem` or `scale-windows|outputs|hidpi|hdr` (60 windows, 3 outputs, 1.5 scale, HDR). `stress-batch` uses contention vetoes, scaling lag, frame pacing and input-to-photon. Single-factor controls run all-off; ABBA requires four runs; nonpositive gauges use absolute diffs.

Mixed uses private buses for `--panel-services`, `--zerotier` and `--notify-burst` (`--no-services` omits).

## Simulated display

`--display sim` (`just stress REF -- --display sim`) runs real scheduling, deadlines and commits on headless 120 Hz vblank. Seeded GPU time uses `--gpu-model under|near|bursty|fixed:MS|counters[:SCALE]|FILE` (`pNN MS` or per-frame `MS`) and `--gpu-seed N`. `stress.md` and `stress-batch` (`sim_*`) report missed vblanks, judder, p50/p99/p99.9 frame times and render-start slack.

## Bench fixtures

`just bench-stress --quick --fixtures DIR` writes `input`, `commits`, `wakeups`, `files-tree` and `panel` to [`DIR/NAME.fix`](../../libs/support/fixtures/src/lib.rs). `stilra_fixtures::load("commits")` reads `$STILRA_FIXTURES` or `.target/fixtures`.

## Hardware checks

HDR journeys need a render node and dma-buf. Frame callbacks mark `mapped`; first-commit feedback reports presentation separately. Physical luminance is unmeasured. Reuse buffers only on release. WM leaves `layer:wallpaper` SHM pools unpinned and drops idle row-diff scratch when quiet.

`overlay-translucent-blend` and `vrr-cursor-only` stay off unless `STILRA_OPT_HW=1`.

- Wakeups: `STAGING_IDLE` active-stream backoff (1 s cap, 100 ms idle), 250 ms `SHM_HOLD`, 10 Hz notification bar, quiet maintenance wakes skip `before_draw`/`flush_clients`.
