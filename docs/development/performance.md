# Optimize resource use

Select `--area performance`. Follow [profiling](profiling.md) and the [method](../agents/PERFORMANCE.md).

Scope: `stilra-wm`, `-panel`, `-launcher`, `-notifications`, `-osd`, `-lock`, `-greeter`, `-polkit`, `-screenshot` and their libraries; `stilra-files`, `-image-viewer`, `-task-manager` only on request. Reduce CPU work, wakeups, GPU rendering, VRAM, RAM duplication, copies and needless synchronization. Justify caches with measurements.

## Desktop stress

`just stress REF` drives the desktop at one revision ([profiling](profiling.md#stress-a-branch)). `--switch A,B` (`--runs` 2+) alternates runs with those switches off and on, printing the `--against-baseline` table; it needs no stored baseline. Multi-change runs: `--against-baseline`. Gauges `vram.sim.*` (live, peak, per-tag bytes) count every device allocation exactly; simulated on lavapipe, unscored. Launch: [startup](startup.md).

## Crate benchmarks

`just bench CRATE [FILTER]` builds `CRATE` at `origin/dev` and the working tree, printing medians, delta, spread and verdict; a change needs twice the larger spread (min 1%). Targets: `benches/NAME.rs` (`harness = false`).

Inner loops need one build: `run_pair(name, old, new)` or `run_switch(name, "opt-switch", routine)` (feature `switches`) interleave both arms; `--head-only` runs only those. Rejected: `tools/perf/techniques.toml`.

`--counters` adds per-arm verdicts for allocations, bytes, peak bytes (`CountingAlloc`), context switches and syscalls; `--json` includes them. `vram_sim` (simulated peak device bytes per call) needs `stilra_sys_vulkan::vk::register_bench_probe()`. `--pin auto|off|CPUS` pins; contended rounds rerun.

## Panel stress

`just bench-stress` mixed runs report panel CPU and wakeups per phase. `--quick`: 16 windows, 2 workspaces, one round, no perf or probes. `--only NAME`: `mixed`, `desktop`, `focus`, `panel`, `zerotier`, `notify` or a journey (also `contend-cpu|io|mem` load; `scale-windows|outputs|hidpi|hdr`: 60 windows, 3 outputs, scale 1.5, HDR; [stress loop](../agents/STRESS-LOOP.md)); `--smoke`: one in 10 s. `stress-batch` scores `contend-*` runs as veto metrics, `scale-*` runs by lag, plus frame pacing and input-to-photon gauges.

Mixed runs with `--rounds` above zero start service workloads on private buses; `--no-services` drops them.

- `--panel-services`: `panel-fixtures` (NetworkManager, BlueZ, MPRIS, UPower, logind).
- `--zerotier`: `stilra-fakes zerotier` cycles unit state every 1.5 s, rewrites network files.
- `--notify-burst`: `stilra-notify` plus a `gdbus` sender: plain, image, action, urgent toasts, a replacement, a close.

Owner gauges: [trace format](../reference/trace.md).

## Bench fixtures

`just bench-stress --quick --fixtures DIR` records `input`, `commits`, `wakeups`, `files-tree` and `panel` streams as `DIR/NAME.fix` text ([format](../../libs/support/fixtures/src/lib.rs)). Benches dev-depend on `stilra-fixtures` and call `stilra_fixtures::load("commits")`, reading `$STILRA_FIXTURES` or `.target/fixtures`.
