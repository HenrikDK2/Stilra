# Optimize resource use

Select `--area performance`. Follow [profiling](profiling.md) for evidence limits and the [method](../agents/PERFORMANCE.md).

Scope: `stilra-wm`, `-panel`, `-launcher`, `-notifications`, `-osd`, `-lock`, `-greeter`, `-polkit`, `-screenshot` and their libraries; `stilra-files`, `-image-viewer` and `-task-manager` only on request. Reduce CPU work and wakeups, GPU rendering, VRAM, RAM duplication and retention, idle power, copies and needless synchronization. Justify caches with measurements; check tradeoffs together, including workspace-switch latency.

## Desktop stress

`just stress REF` drives the whole desktop at one revision ([profiling](profiling.md#stress-a-branch)). Run it for base and head and compare CPU, memory, frame pacing and wakeups. Report lavapipe GPU work as lavapipe, never physical GPU gains.

## Crate benchmarks

`just bench CRATE [FILTER] [--base REF] [--head REF|worktree]` builds only `CRATE` and its dependencies at `origin/dev` and the working tree by default, and prints medians, delta, spread and a verdict. A change counts beyond twice the larger spread (at least 1%). Benchmarks are `benches/NAME.rs` targets with `harness = false` and the `stilra-microbench` dev-dependency; both sides run the head's sources. `Bench::run_pair(name, old, new)` times two functions of one binary interleaved: no second tree, about 1 s per function; the base builds only for plain `run` benchmarks and is cached by revision. Sampling stops when the verdict is settled or after `--budget-ms` (1000) per function.

```rust
let mut bench = stilra_microbench::Bench::from_args();
bench.run("parse/events100", || parse(black_box(text)));
```

## Panel stress

`just bench-stress` mixed runs report panel CPU and wakeups per phase. Wakeups are procfs voluntary context switches. `--quick`: 16 windows, 2 workspaces, one round, no perf recording or probes; later flags override. `--only NAME`: `mixed`, `desktop`, `focus`, `panel`, `zerotier` or `notify`. `--no-probes` skips the desktop binding and Firefox focus probes.

Mixed runs with `--rounds` above zero start all service workloads on private buses; hidden, desktop-only and focus-only runs reject them. `--no-services` drops the defaults; add a flag to keep one.

- `--panel-services`: `panel-fixtures` (NetworkManager, BlueZ, MPRIS, UPower, logind); a driver changes scan strengths, battery and tracks every few seconds.
- `--zerotier`: `stilra-fakes zerotier` cycles the unit state every 1.5 s and rewrites network files behind `systemctl` and `zerotier-cli` stand-ins.
- `--notify-burst`: `stilra-notify` plus a `gdbus` sender: plain, image, action and urgent toasts, a replacement and a close, then rests 3.5 s. Toasts expire after 3 s, urgent ones stay; all close before settle, so idle measures an empty daemon (about 0.5 wakeups/s).

Fixture CPU is harness work. Compare only runs with matching flags.
