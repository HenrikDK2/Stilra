# Performance method

Scope, tools and priorities are in [performance](../development/performance.md); runs follow [long workloads](LONG-WORKLOADS.md) and the [stress loop](STRESS-LOOP.md).

## Cycle

Reuse evidence; record revisions and noise; match workloads. Trace costs to owners, rank by impact, confidence and risk, implement, then compare equivalent measurements for correctness, latency and resource regressions.

## Acceptance

Cover the scope. Record benefits, uncertainty, regression coverage and why you stopped. Classify remaining costs as unavoidable, external, accepted or future. Never claim physical GPU gains from software rendering or fixtures.

## Continuous optimization

Keep continuous requests active across reports. Convergence requires two consecutive complete independent audits of the same unchanged target without actionable findings; any finding or change resets it. Respect stops and scope; report what would unblock external blockers.

## Optimization switches

Guard a new path with `stilra_sys::opt!("name")` beside the old code, tagged `// opt-switch: owner=NAME since=YYYY-MM-DD`; a pure either-or is `opt_pick!("name", new, old)`. Product builds expand to the new path; builds with `test-switches` read `STILRA_OPT` (`all`, `none`, `a,b`, `all,-c`), so one build measures many optimizations: `bench-stress --opt MASK` passes it to wm and clients and notes it in `stress.md`. `profiler.json` lists each site's `opt_switches` hits; a switch with zero hits was not exercised, so its comparison says nothing.

`just opt-verify` runs the affected tests, journeys and wm-pixels scenes with `STILRA_OPT=all STILRA_OPT_VERIFY=all`: `opt_pick!` compares both branches, `opt_verify!("name")` gates digest checks for impure sites. A failure bisects to its switch. Never time with verify on.

Switches expire after 14 days (`just opt lint`, part of `just lint`): remove the old branch and the tag.

## Function iteration

Prefer `just bench CRATE [FILTER]` for function-level work; `just stress` only for whole-system evidence and the per-batch confirmation. Fastest: `bench.run_pair(name, old, new)` keeps an `old_` copy in one bench binary (one incremental build, about 1 s per function, no base tree). Two-revision mode caches its base.

## Compile cost

`just compile-bench --base REF --head REF [--profile flow|bench-fast|release] [--touch CRATE]... [--prefixes]` rebuilds in warm lanes with sccache off. Its metric is user instructions of the cargo tree (`perf stat`); without perf (cloud) wall time and per-unit timings are shown. `--prefixes` attributes cost per commit.
