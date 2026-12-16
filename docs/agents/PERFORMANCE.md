# Performance method

Scope, tools and priorities are in [performance](../development/performance.md); runs follow [long workloads](LONG-WORKLOADS.md) and the [stress loop](STRESS-LOOP.md).

## Cycle

Iterate: measure, fix the top cost, remeasure (median of 5 warm runs). Stop only after 3 consecutive iterations where nothing improves over 5%. Rank costs by impact, confidence and risk; compare equivalent measurements for correctness, latency and resource regressions.

## Acceptance

Cover the scope. Record benefits, uncertainty, regression coverage and why you stopped. Classify remaining costs as unavoidable, external, accepted or future. Never claim physical GPU gains from software rendering or fixtures.

## Continuous optimization

Keep requests active across reports. Audits converge after two consecutive complete audits of the unchanged target find nothing actionable; findings reset it. Respect stops and scope; report external blockers.

## Optimization switches

Guard a new path with `stilra_sys::opt!("name")` beside the old code, tagged `// opt-switch: owner=NAME since=YYYY-MM-DD`; a pure either-or is `opt_pick!("name", new, old)`. Product builds expand to the new path; builds with `test-switches` read `STILRA_OPT` (`all`, `none`, `a,b`, `all,-c`); one build measures many: `bench-stress --opt MASK` passes it to wm and clients and notes it in `stress.md`. `profiler.json` lists each site's `opt_switches` hits; a switch with zero hits was not exercised, so its comparison says nothing.

`just opt-verify` runs the affected tests, journeys and wm-pixels scenes with `STILRA_OPT=all STILRA_OPT_VERIFY=all`: `opt_pick!` compares both branches, `opt_verify!("name")` gates digest checks for impure sites. A failure bisects to its switch.

Switches expire after 14 days (`just opt lint`, part of `just lint`): remove the old branch and the tag.

## Function iteration

Prefer `just bench CRATE [FILTER]` for function-level work; `just stress` only for whole-system evidence and the per-batch confirmation. Keep warm edit-to-verdict under 5 s (small fixtures; image 3.8 s, font 4.6 s). `bench.run_pair(name, old, new)` keeps an `old_` copy in one bench binary. Two-revision mode caches its base.

## Compile cost

`just compile-bench --base REF --head REF [--profile flow|bench-fast|release] [--touch CRATE]... [--prefixes]` rebuilds in warm lanes with sccache off. Metric: cargo-tree user instructions (`perf stat`); without perf, wall time and per-unit timings. `--prefixes` attributes cost per commit.

## Static check

`just tool check-perf` flags common anti-patterns and names each fix; mark a reviewed exception `// perf-ok: reason`.
