# Performance method

Scope, tools and priorities: [performance](../development/performance.md). Runs follow [long workloads](LONG-WORKLOADS.md) and the [stress loop](STRESS-LOOP.md).

## Cycle

Iterate: measure, fix costs in score order, remeasure (median of 5 warm runs); every row gets a final status. Stop after 3 consecutive iterations where nothing improves over 5%. Rank costs by impact, confidence and risk; compare equivalent measurements for correctness, latency and resource regressions.

## Acceptance

Cover the scope. Record benefits, uncertainty, regression coverage and why you stopped. Classify remaining costs as unavoidable, external, accepted or future. No physical GPU gains from software rendering or fixtures.

## Evidence sources

Each ledger or optimization row records its source: `cloud` (CPU, RAM) or `owner` (GPU, VRAM, latency; needs an owner capture). Spend cloud measurement time on cloud rows; owner rows ship with tests and wait for the next capture.

## Batch measurement

Implementation workers prove correctness only (SHARED pre-push rule). A separate haiku session per workload group measures all new switches together; `stress-batch` runs only there.

## Continuous optimization

Audits converge after two consecutive complete audits of the unchanged target find nothing actionable; findings reset it. Respect stops and scope; report external blockers.

## Optimization switches

Guard new paths with `stilra_sys::opt!("name")` beside the old code, tagged `// opt-switch: owner=NAME since=YYYY-MM-DD`; a pure either-or is `opt_pick!("name", new, old)`. Builds with `test-switches` read `STILRA_OPT` (`all`, `none`, `a,b`, `all,-c`); `bench-stress --opt MASK` measures many. Put `opt_active!("name")` on the new path: `opt_switches` report gate `hits` and new-path `active`; zero means not exercised. Names: `opt/registry.rs`; tests: `with_opt`.

`just opt-verify` runs affected tests, journeys and wm-pixels scenes with `STILRA_OPT=all STILRA_OPT_VERIFY=all`; a failure bisects to its switch. Switches expire after 14 days (`just opt lint`): remove the old branch and tag.

## Function iteration

Prefer `just bench CRATE [FILTER]`; `just stress` only for whole-system evidence. Keep warm edit-to-verdict under 5 s.

## Compile cost

`just compile-bench --base REF --head REF [--profile P] [--touch CRATE] [--prefixes]` rebuilds in warm lanes with sccache off. Metric: user instructions (`perf stat`), else wall time; `--prefixes` attributes cost per commit.

## Static check

`just tool check-perf` flags anti-patterns; mark a reviewed exception `// perf-ok: reason`.
