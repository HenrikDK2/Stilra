# Optimize resource use

Select `--area performance`. Follow [profiling](profiling.md) and the [method](../agents/PERFORMANCE.md).

Scope: `stilra-wm`, `-panel`, `-launcher`, `-notifications`, `-osd`, `-lock`, `-greeter`, `-polkit`, `-screenshot` and libraries; `stilra-files`, `-image-viewer`, `-task-manager` on request. Reduce CPU, wakeups, GPU, VRAM, RAM duplication, copies, synchronization. Measure caches.

## Desktop stress

`just stress REF` drives the desktop at one revision ([profiling](profiling.md#stress-a-branch)). `--switch A,B` (`--runs` 2+) alternates runs with those switches off and on, printing the `--against-baseline` table. Gauges `vram.sim.*` (live, peak, per-tag bytes) count every device allocation exactly; simulated on lavapipe, unscored. [Startup](startup.md).

`input echo` drives `wm-bench surface echo`. `gauges.input_trace`: keyboard and mouse p50/p99 per stage and end to end; without a flip it ends at render submit; headless is simulated.

## Crate benchmarks

`just bench CRATE [FILTER]` builds `CRATE` at `origin/dev` and the working tree, printing medians, delta, spread, verdict; a change needs twice the larger spread (min 1%). Targets: `benches/NAME.rs` (`harness = false`).

Inner loops: `run_pair(name, old, new)` or `run_switch(name, "opt-switch", routine)` (feature `switches`) interleave both arms; `--head-only` runs only those. Rejected: `tools/perf/techniques.toml`.

`--counters` adds per-arm verdicts for allocations, bytes, peak bytes (`CountingAlloc`), context switches and syscalls; `--json` includes them. `vram_sim` (simulated peak device bytes per call) needs `stilra_sys_vulkan::vk::register_bench_probe()`. Benches add `gpu.sim.*` via `vk::sim_counters::register_bench()` ([gauges](../reference/trace.md#gpu-sim)). `--pin auto|off|CPUS` pins; contended rounds rerun.

## Panel stress

`just bench-stress` mixed runs report panel CPU and wakeups per phase. `--quick`: 16 windows, 2 workspaces, one round, no perf or probes. `--only NAME`: `mixed`, `desktop`, `focus`, `panel`, `zerotier`, `notify` or a journey (also `contend-cpu|io|mem` load; `scale-windows|outputs|hidpi|hdr`: 60 windows, 3 outputs, scale 1.5, HDR; [stress loop](../agents/STRESS-LOOP.md)); `--smoke`: one in 10 s. `stress-batch` scores `contend-*` runs as veto metrics, `scale-*` runs by lag, plus frame pacing and input-to-photon gauges.

Mixed runs with rounds start service workloads on private buses; `--no-services` drops them.

- `--panel-services`: `panel-fixtures` (NetworkManager, BlueZ, MPRIS, UPower, logind).
- `--zerotier`: `stilra-fakes zerotier` cycles unit state every 1.5 s.
- `--notify-burst`: `stilra-notify` plus a `gdbus` sender: toasts, a replacement, a close.

Owner gauges: [trace format](../reference/trace.md).

## Bench fixtures

`just bench-stress --quick --fixtures DIR` records `input`, `commits`, `wakeups`, `files-tree` and `panel` streams as `DIR/NAME.fix` ([format](../../libs/support/fixtures/src/lib.rs)). Benches dev-depend on `stilra-fixtures`: `stilra_fixtures::load("commits")` reads `$STILRA_FIXTURES` or `.target/fixtures`.
