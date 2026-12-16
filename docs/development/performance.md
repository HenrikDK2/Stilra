# Optimize resource use

Select `--area performance`. Follow [profiling](profiling.md) for evidence limits. Challenge conventional designs with evidence; preserve correctness and responsiveness.

## Desktop scope

Desktop (DE) optimization covers `wm`, `panel`, `launcher`, `notifications`, `on-screen-display`, `lock-screen`, `greeter`, `polkit-auth`, `screenshot` and their libraries. `file-manager`, `image-viewer` and `task-manager` only on request.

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

## Cycle

Retrieve existing evidence; record revisions and noise; match workloads. Trace costs to owners, rank by impact, confidence and risk, implement, then compare equivalent measurements for correctness, latency and resource regressions.

## Acceptance

Cover the requested scope. Record benefits, uncertainty, regression coverage and why you stopped. Classify remaining costs as unavoidable, external, accepted or future. Never claim physical GPU gains from software rendering or fixtures.

## Continuous optimization

Keep continuous requests active across reports and passing tests. Convergence requires two consecutive complete independent audits of the same unchanged target without actionable findings; any finding or change resets it. Respect stops and scope; report what would unblock external blockers.
