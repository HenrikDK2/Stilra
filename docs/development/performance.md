# Optimize resource use

Measure CPU, wakeups, GPU, memory, copies and synchronization. See [measuring](measuring.md), [profiling](profiling.md) and [stress loop](stress-loop.md).

Scope includes `stilra-wm`, `-panel`, `-launcher`, `-notifications`, `-osd`, `-lock`, `-greeter`, `-polkit`, `-screenshot` and libraries. `stilra-files`, `-image-viewer` and `-task-manager` on request.

## Desktop stress

[Branch stress](profiling.md#stress-a-branch) and [startup](startup.md). `--switch A,B` alternates off/on. `vram.sim.*` counts unscored simulated allocations. `input echo` drives `wm-bench surface echo`, which queues one commit per event through backpressure. Scaled damage rounds outwards. Direct sharing requires a confirmed copy. `gauges.input_trace` reports keyboard/mouse p50/p99 through the last observed stage. Only simulated traces may end at submission without a flip. Compare distinct GPU clock readings alongside matched frame counts. A slow frame can share a reading with its neighbors. The collector scans the cache at capture boundaries.

`just build` excludes tool fixtures.

## Crate benchmarks

`just bench CRATE [FILTER]` compares `origin/dev` against your tree. Effects need twice the larger spread (min 1%). Use `benches/NAME.rs` (`harness = false`).

- `run_pair(name, old, new)` and `run_switch(name, "opt-switch", routine)` (feature `switches`) interleave arms. `--head-only` runs head.
- `--counters` scores allocations, bytes, peaks (`CountingAlloc`), context switches and syscalls.
- `vram_sim` needs `stilra_sys_vulkan::vk::register_bench_probe()`; `gpu.sim.*` ([gauges](../reference/trace.md#gpu-sim)) needs `vk::sim_counters::register_bench()`.
- `--pin auto|off|CPUS` sets affinity. Contended rounds rerun.

Rejected techniques live in `tools/perf/techniques.toml`.

## Panel stress

`just bench-stress` reports panel CPU/wakeups per phase. `--quick` shrinks it. `--smoke` takes about 10 s. `--only NAME` selects `mixed`, `desktop`, `focus`, `panel`, `zerotier`, `notify`, journeys, `contend-cpu|io|mem` or `scale-windows|outputs|hidpi|hdr` (60 windows, 3 outputs, 1.5 scale, HDR). `stress-batch` uses contention vetoes, scaling lag, frame pacing and input-to-photon. Single-factor controls are all-off. ABBA requires all four runs. Nonpositive gauges use absolute differences.

Mixed uses private buses for `--panel-services` (`panel-fixtures`), `--zerotier` (`stilra-fakes zerotier`) and `--notify-burst` (`stilra-notify` toasts). Omit with `--no-services`.

## Simulated display

`--display sim` (also `just stress REF -- --display sim`) runs real scheduling, deadlines and commits on headless 120 Hz vblank. Seeded GPU time uses `--gpu-model under|near|bursty|fixed:MS|counters[:SCALE]|FILE` (`pNN MS` or per-frame `MS`) and `--gpu-seed N`. `stress.md` and `stress-batch` (`sim_*`) report missed vblanks, judder, p50/p99/p99.9 frame times and render-start slack.

## Bench fixtures

`just bench-stress --quick --fixtures DIR` writes `input`, `commits`, `wakeups`, `files-tree` and `panel` to [`DIR/NAME.fix`](../../libs/support/fixtures/src/lib.rs). `stilra_fixtures::load("commits")` reads `$STILRA_FIXTURES` or `.target/fixtures`.

## Hardware checks

HDR journeys require a render node and dma-buf. A frame callback marks `mapped`. First-commit feedback reports presentation separately. Physical luminance remains unmeasured. Reuse buffers only on release.

`overlay-translucent-blend` (blending overlay planes) and `vrr-cursor-only` (cursor commits under VRR) stay off unless `STILRA_OPT_HW=1`, pending owner KMS measurements.
