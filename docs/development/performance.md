# Optimize resource use

Select `--area performance`. Follow [profiling](profiling.md) for evidence limits. Challenge conventional designs with evidence; preserve correctness and responsiveness.

## Desktop scope

Desktop (DE) optimization covers `stilra-wm`, `stilra-panel`, `stilra-launcher`, `stilra-notifications`, `stilra-osd`, `stilra-lock`, `stilra-greeter`, `stilra-polkit`, `stilra-screenshot` and their libraries. `stilra-files`, `stilra-image-viewer` and `stilra-task-manager` only on request.

## Priorities

Reduce CPU work and wakeups, GPU rendering, VRAM, RAM duplication and retention, idle power, copies and needless synchronization. Justify caches with measurements. Check tradeoffs together, including workspace-switch latency.

## Tools

Two tools measure performance.

### Desktop stress

`just stress REF` drives the whole desktop at one revision in its own environment. Run it for base and head (`just stress origin/dev`, `just stress HEAD`) and compare end-to-end CPU, memory, frame pacing and wakeups; see [profiling](profiling.md#stress-a-branch).

Measure GPU work with the Mesa software renderer (lavapipe) through `just stress`; report it as lavapipe results, never as physical GPU gains.

### Crate benchmarks

`just bench CRATE [FILTER] [--base REF] [--head REF|worktree]` builds only `CRATE` and its dependencies, at `origin/dev` and the working tree by default, and prints base and head medians, delta, spread and a verdict. A change counts beyond twice the larger spread (at least 1%). Runs alternate base and head.

Benchmarks are `benches/NAME.rs` targets with `harness = false` and the `stilra-microbench` dev-dependency:

```rust
let mut bench = stilra_microbench::Bench::from_args();
bench.run("parse/events100", || parse(black_box(text)));
```

Both sides run the head's benchmark sources. Examples: `stilra-sys-pixels`, `stilra-json`, `stilra-font`.

Agent workflow: [performance method](../agents/PERFORMANCE.md).
