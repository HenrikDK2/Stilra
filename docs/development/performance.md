# Optimize resource use

Select `--area performance`. Follow [profiling](profiling.md) for evidence limits and the [method](../agents/PERFORMANCE.md).

Scope: `stilra-wm`, `-panel`, `-launcher`, `-notifications`, `-osd`, `-lock`, `-greeter`, `-polkit`, `-screenshot` and their libraries; `stilra-files`, `-image-viewer` and `-task-manager` only on request. Reduce CPU work and wakeups, GPU rendering, VRAM, RAM duplication and retention, copies and needless synchronization. Justify caches with measurements; check tradeoffs together, including workspace-switch latency.

## Desktop stress

`just stress REF` drives the whole desktop at one revision ([profiling](profiling.md#stress-a-branch)). Compare base and head on CPU, memory, frame pacing and wakeups. Report lavapipe GPU work as lavapipe, never physical GPU gains. App launch: [startup](startup.md).

## Crate benchmarks

`just bench CRATE [FILTER] [--base REF] [--head REF|worktree]` builds only `CRATE` at `origin/dev` and the working tree, printing medians, delta, spread and a verdict. A change counts beyond twice the larger spread (at least 1%). Benchmarks are `benches/NAME.rs` targets with `harness = false` and the `stilra-microbench` dev-dependency; both sides run the head's sources. `Bench::run_pair` compares two functions in one binary.

```rust
let mut bench = stilra_microbench::Bench::from_args();
bench.run("parse/events100", || parse(black_box(text)));
```

## Panel stress

`just bench-stress` mixed runs report panel CPU and wakeups per phase. Wakeups are procfs voluntary context switches. `--quick`: 16 windows, 2 workspaces, one round, no perf or probes; later flags override. `--only NAME`: `mixed`, `desktop`, `focus`, `panel`, `zerotier`, `notify` or a journey (also `contend-cpu|io|mem`: bounded CPU, file-copy and memory loads under focus input; `scale-windows|outputs|hidpi|hdr`: 60 windows, 3 outputs, scale 1.5, HDR; [stress loop](../agents/STRESS-LOOP.md)); `--smoke` runs one in 10 s. `--no-probes` skips the desktop and Firefox probes. `stress-batch` scores `contend-*` runs as veto metrics: wm lag under load and its slowdown against the baseline phase; `scale-*` runs score lag at scale. Frame pacing and input-to-photon gauges of the same capture apply too.

Mixed runs with `--rounds` above zero start all service workloads on private buses; other modes reject them. `--no-services` drops the defaults; add a flag to keep one.

- `--panel-services`: `panel-fixtures` (NetworkManager, BlueZ, MPRIS, UPower, logind); a driver varies them.
- `--zerotier`: `stilra-fakes zerotier` cycles the unit state every 1.5 s and rewrites network files behind stand-ins.
- `--notify-burst`: `stilra-notify` plus a `gdbus` sender: plain, image, action and urgent toasts, a replacement and a close, then rests 3.5 s. Toasts expire after 3 s, urgent ones stay; all close before settle (idle: about 0.5 wakeups/s).

Fixture CPU is harness work; compare matching flags.

Animation frames: mix channel pairs per multiply, skip unchanged rows.

Owner gauges: [trace format](../reference/trace.md).
