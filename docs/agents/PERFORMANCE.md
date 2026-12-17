# Performance method

Links: [performance](../development/performance.md), [long workloads](LONG-WORKLOADS.md), [stress loop](STRESS-LOOP.md).

## Weights

Source `libs/support/score` (test-checked). All areas score: latency ×5, GPU ×4, VRAM ×3, CPU ×2, RAM ×1, input-to-photon ×5, frame pacing ×5, contention latency ×5, time to interactive ×4, client impact ×4, transitions ×3, idle cost ×3, memory growth ×2, other-process CPU ×2, other-process RAM ×1, disk I/O ×1, stilra-wm RAM ×4 while RSS exceeds 100 MiB. Scale: base metrics. Power out of scope.

## Cycle

Iterate: measure, fix costs in score order, remeasure (5 warm-run median); every row gets a final status. Stop after 3 consecutive iterations where none improves over 5%. Rank by impact, confidence, risk; compare equivalent measurements for correctness, latency, resource regressions.

## Acceptance

Cover the scope. Record benefits, uncertainty, regression coverage, why you stopped. Classify leftovers as unavoidable, external, accepted or future. No physical GPU gains from software rendering or fixtures.

## Evidence sources

Rows record `cloud` (CPU, RAM, others) or `owner` (GPU, VRAM, input-to-photon, transitions, client impact; needs a capture). Owner rows ship with tests, await the next capture; cloud rows get cloud time.

## Batch measurement

Workers prove correctness only. A separate haiku session per workload group measures all new switches; `stress-batch` runs only there.

## Continuous optimization

Audits converge after two consecutive complete audits of an unchanged target find nothing actionable; findings reset. Respect stops, scope; report external blockers.

## Optimization switches

Guard new paths with `stilra_sys::opt!("name")` beside old code, tagged `// opt-switch: owner=NAME since=YYYY-MM-DD`; either-or uses `opt_pick!("name", new, old)`. `test-switches` builds read `STILRA_OPT`; `bench-stress --opt MASK` measures many. Mark new paths `opt_active!("name")`; zero `hits` or `active` means unexercised. `just opt-verify` runs affected tests, journeys, wm-pixels under `STILRA_OPT=all STILRA_OPT_VERIFY=all`; failures bisect to a switch. Switches expire after 14 days (`just opt lint`): remove old branch, tag.

## Tools

Prefer `just bench CRATE [FILTER]`; `just stress` only for whole-system evidence; keep warm edit-to-verdict under 5 s. `just compile-bench --base REF --head REF [--prefixes]` rebuilds in warm lanes, sccache off; metric user instructions (`perf stat`), else wall time; `--prefixes` attributes per commit. `just tool check-perf` flags anti-patterns; mark reviewed exceptions `// perf-ok: reason`.
