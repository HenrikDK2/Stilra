# Optimize resource use

Find and cut waste with [profiling](profiling.md), [measuring](measuring.md) and the [stress loop](stress-loop.md).

Reduce CPU, wakeups, GPU, VRAM, duplicated RAM, copies and synchronization, and measure caches. Scope: `stilra-wm`, `-panel`, `-launcher`, `-notifications`, `-osd`, `-lock`, `-greeter`, `-polkit`, `-screenshot` and libraries; `stilra-files`, `-image-viewer` and `-task-manager` on request.

## Desktop stress

`just stress REF` drives the desktop at one revision ([profiling](profiling.md#stress-a-branch), [startup](startup.md)). `--switch A,B` alternates off and on.

`vram.sim.*` gauges count device allocations exactly (simulated on lavapipe, unscored). `input echo` drives `wm-bench surface echo`. `gauges.input_trace` gives keyboard and mouse p50/p99 per stage and end to end. Without a flip it ends at render submit. Headless is simulated.

Pointer motion skips focus-lock scans on empty or unchanged focus. Grab delivery reuses the validated surface index. [Rendering and thumbnail experiments](render-measurements.md): work counts, verification.

## Crate benchmarks

`just bench CRATE [FILTER]` compares `origin/dev` with the working tree; a change needs twice the larger spread (min 1%). Targets: `benches/NAME.rs` (`harness = false`).

Inner loops: `run_pair(name, old, new)` or `run_switch(name, "opt-switch", routine)` (feature `switches`) interleave both arms; `--head-only` runs only those. Rejected: `tools/perf/techniques.toml`.

`--counters` adds verdicts for allocations, bytes, peak bytes (`CountingAlloc`), context switches and syscalls. `vram_sim` needs `stilra_sys_vulkan::vk::register_bench_probe()`. Benches add `gpu.sim.*` via `vk::sim_counters::register_bench()` ([gauges](../reference/trace.md#gpu-sim)). `--pin auto|off|CPUS` pins; contended rounds rerun.

## Panel stress

`just bench-stress` mixed runs report panel CPU and wakeups per phase.

`--quick`: small run. `--smoke`: 10 s. `--only NAME` picks `mixed`, `desktop`, `focus`, `panel`, `zerotier`, `notify`, a journey, `contend-cpu|io|mem` load or `scale-windows|outputs|hidpi|hdr` (60 windows, 3 outputs, scale 1.5, HDR; [stress loop](stress-loop.md)). `stress-batch` scores `contend-*` runs as veto metrics and `scale-*` runs by lag, plus frame pacing and input-to-photon gauges.

Mixed runs with rounds start service workloads on private buses (`--no-services` drops them): `--panel-services` (`panel-fixtures`), `--zerotier` (`stilra-fakes zerotier`) and `--notify-burst` (`stilra-notify` toasts). Owner gauges: [trace format](../reference/trace.md).

## Simulated display

`--display sim` runs the real scheduling, deadlines and commits on a headless 120 Hz vblank clock, GPU time from a seeded model: `--gpu-model under|near|bursty|fixed:MS|counters[:SCALE]|FILE` (`pNN MS` percentiles or per-frame `MS`), `--gpu-seed N`. `stress.md` and `stress-batch` (`sim_*`) report simulated missed vblanks, judder, frame time p50/p99/p99.9 and render-start slack. `just stress REF` takes it after `--`.

## Bench fixtures

`just bench-stress --quick --fixtures DIR` records `input`, `commits`, `wakeups`, `files-tree` and `panel` streams as `DIR/NAME.fix` ([format](../../libs/support/fixtures/src/lib.rs)). `stilra_fixtures::load("commits")` reads `$STILRA_FIXTURES` or `.target/fixtures`.

## Hardware switches

`overlay-translucent-blend` (translucent surfaces on blending overlay planes) and `vrr-cursor-only` (cursor commits under VRR) stay off unless `STILRA_OPT_HW=1`, until measured on owner KMS hardware.
