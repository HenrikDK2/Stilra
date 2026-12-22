# Optimize resource use

Reduce CPU, wakeups, GPU, VRAM, duplicated RAM, copies and synchronization, and measure caches. Method: [measuring](measuring.md), [profiling](profiling.md), [stress loop](stress-loop.md).

Scope: `stilra-wm`, `-panel`, `-launcher`, `-notifications`, `-osd`, `-lock`, `-greeter`, `-polkit`, `-screenshot` and libraries; `stilra-files`, `-image-viewer` and `-task-manager` on request.

## Desktop stress

To run one revision, see [stress a branch](profiling.md#stress-a-branch); [startup](startup.md) times app launches. `--switch A,B` alternates switches off and on. `vram.sim.*` gauges count device allocations exactly (simulated, unscored). `input echo` drives `wm-bench surface echo`. `gauges.input_trace` gives keyboard and mouse p50/p99 per stage and end to end; without a flip it ends at render submit.

## Crate benchmarks

`just bench CRATE [FILTER]` compares `origin/dev` with the working tree; a change needs twice the larger spread (min 1%). Targets are `benches/NAME.rs` (`harness = false`).

- Inner loops: `run_pair(name, old, new)` or `run_switch(name, "opt-switch", routine)` (feature `switches`) interleave both arms; `--head-only` runs only those.
- `--counters` adds verdicts for allocations, bytes, peak bytes (`CountingAlloc`), context switches and syscalls.
- `vram_sim` needs `stilra_sys_vulkan::vk::register_bench_probe()`; `gpu.sim.*` ([gauges](../reference/trace.md#gpu-sim)) needs `vk::sim_counters::register_bench()`.
- `--pin auto|off|CPUS` pins; contended rounds rerun.

Rejected techniques are listed in `tools/perf/techniques.toml`.

## Panel stress

`just bench-stress` mixed runs report panel CPU and wakeups per phase. `--quick` is small; `--smoke` runs one in 10 s. `--only NAME` picks `mixed`, `desktop`, `focus`, `panel`, `zerotier`, `notify`, a journey, `contend-cpu|io|mem` load or `scale-windows|outputs|hidpi|hdr` (60 windows, 3 outputs, scale 1.5, HDR). `stress-batch` scores `contend-*` as veto metrics and `scale-*` by lag, plus frame pacing and input-to-photon.

Mixed runs with rounds start service workloads on private buses: `--panel-services` (`panel-fixtures`), `--zerotier` (`stilra-fakes zerotier`), `--notify-burst` (`stilra-notify` toasts); `--no-services` drops them.

## Simulated display

`--display sim` (also after `--` in `just stress REF`) runs real scheduling, deadlines and commits on a headless 120 Hz vblank clock. GPU time is a seeded model: `--gpu-model under|near|bursty|fixed:MS|counters[:SCALE]|FILE` (`pNN MS` percentiles or per-frame `MS`), `--gpu-seed N`. `stress.md` and `stress-batch` (`sim_*`) report missed vblanks, judder, frame time p50/p99/p99.9 and render-start slack.

## Bench fixtures

`just bench-stress --quick --fixtures DIR` records `input`, `commits`, `wakeups`, `files-tree` and `panel` streams as `DIR/NAME.fix` ([format](../../libs/support/fixtures/src/lib.rs)). `stilra_fixtures::load("commits")` reads `$STILRA_FIXTURES` or `.target/fixtures`.

## Hardware switches

`overlay-translucent-blend` (translucent surfaces on blending overlay planes) and `vrr-cursor-only` (cursor commits under VRR) stay off unless `STILRA_OPT_HW=1`, until measured on owner KMS hardware.
