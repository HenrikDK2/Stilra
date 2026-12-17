# Optimize resource use

Select `--area performance`. Follow [profiling](profiling.md) and the [method](../agents/PERFORMANCE.md).

Scope: `stilra-wm`, `-panel`, `-launcher`, `-notifications`, `-osd`, `-lock`, `-greeter`, `-polkit`, `-screenshot` and their libraries; `stilra-files`, `-image-viewer`, `-task-manager` only on request. Reduce CPU work, wakeups, GPU rendering, VRAM, RAM duplication and retention, copies and needless synchronization. Justify caches with measurements; weigh workspace-switch latency.

## Desktop stress

`just stress REF` drives the desktop at one revision; compare base and head ([profiling](profiling.md#stress-a-branch)). App launch: [startup](startup.md).

## Crate benchmarks

`just bench CRATE [FILTER] [--base REF] [--head REF|worktree]` builds `CRATE` at `origin/dev` and the working tree, printing medians, delta, spread, verdict. A change needs twice the larger spread (min 1%). Benchmarks are `benches/NAME.rs` targets (`harness = false`, `stilra-microbench` dev-dependency) running the head's sources. `Bench::run_pair` compares two functions.

```rust
let mut bench = stilra_microbench::Bench::from_args();
bench.run("parse/events100", || parse(black_box(text)));
```

## Panel stress

`just bench-stress` mixed runs report panel CPU and wakeups per phase. `--quick`: 16 windows, 2 workspaces, one round, no perf or probes; later flags override. `--only NAME`: `mixed`, `desktop`, `focus`, `panel`, `zerotier`, `notify` or a journey (also `contend-cpu|io|mem`: bounded CPU, file-copy, memory load under focus input; `scale-windows|outputs|hidpi|hdr`: 60 windows, 3 outputs, scale 1.5, HDR; [stress loop](../agents/STRESS-LOOP.md)); `--smoke`: one in 10 s. `--no-probes` skips desktop and Firefox probes. `stress-batch` scores `contend-*` runs as veto metrics (wm lag under load, slowdown against baseline) and `scale-*` runs by lag at scale, plus frame pacing and input-to-photon gauges.

Mixed runs with `--rounds` above zero start all service workloads on private buses; other modes reject them. `--no-services` drops defaults; add a flag to keep one.

- `--panel-services`: `panel-fixtures` (NetworkManager, BlueZ, MPRIS, UPower, logind), varied by a driver.
- `--zerotier`: `stilra-fakes zerotier` cycles unit state every 1.5 s and rewrites network files.
- `--notify-burst`: `stilra-notify` plus a `gdbus` sender: plain, image, action and urgent toasts, a replacement and a close, then rests 3.5 s.

Fixture CPU is harness work; compare matching flags. Owner gauges: [trace format](../reference/trace.md).

## Bench fixtures

`just bench-stress --quick --fixtures DIR` (mixed run) records `input`, `commits`, `wakeups`, `files-tree` and `panel` streams as `DIR/NAME.fix` text ([format](../../libs/support/fixtures/src/lib.rs)). Benches dev-depend on `stilra-fixtures` and call `stilra_fixtures::load("commits")`, reading `$STILRA_FIXTURES` or `.target/fixtures`.
