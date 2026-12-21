# Stress loop and cloud host facts

Operational reference for cloud measurements, optimization switches, stress screening, and iteration speed. See [performance](performance.md) and [profiling](profiling.md).

## Cloud host facts
- **Lavapipe:** cloud GPU, VRAM, frame pacing, and input-to-photon numbers are `simulated` A/B evidence via `--display sim` and sim counters; hardware absolutes need an owner calibration capture.
- **Stress sizing:** stress runs auto-size to host RAM; pass `-- --quick` if a run OOMs. `bench-stress` and `stress-batch` enable `test-switches`.
- **Scoring (`libs/support/score`):** latency ×5, GPU ×4, VRAM ×3, CPU ×2, RAM ×1, input-to-photon ×5, frame pacing ×5, contention latency ×5, time to interactive ×4, client impact ×4, transitions ×3, idle cost ×3, memory growth ×2, other-process CPU ×2, other-process RAM ×1, disk I/O ×1, stilra-wm RAM ×4 while RSS exceeds 100 MiB. Power is out of scope.
- Profile scores match libraries by path and processes by binary name, pairing same-name peers in PID order. Tables retain display PIDs and per-capture weights. Higher-is-better costs measure the shortfall below the reference.

## Optimization switches
- Guard new paths with `stilra_sys::opt!("name")` (`opt_pick!`, `opt_active!`) tagged `// opt-switch: owner=NAME since=YYYY-MM-DD`.
- Verify with `just opt-verify` (`STILRA_OPT=all STILRA_OPT_VERIFY=all`); switches expire after 14 days (`just opt lint`).
- Release builds compile `opt!` on; never push an unmeasured switch.

## Stress screening & confirmation
- **Iterate:** `just stress REF --lane NAME --profile bench-fast -- --quick` (quick noise σ: wm CPU 3.5%, per-frame CPU 8–15%, lag p95 15%, PSS 21%).
- **Batch screen:** `just stress-batch REF --switches a,b,c -- STRESS_ARGS` runs Plackett-Burman + adaptive ABBA blocks (`--metric instructions` when `perf` is available; lag p95 or PSS regression vetoes).
- **Confirm:** release full workload, 3 runs per side in one session: `just stress BASE --runs 3`, `just stress HEAD --runs 3`, `just stress-compare --confirm BASE_DIR -- HEAD_DIR`.
- **Verdicts:** `unclear` moved but is unproven; `INCONCLUSIVE` needs more runs on both sides. Tables state the smallest change their runs show. Missing evidence exits nonzero.
- **Slower frames:** read `compose p50 ms`; CPU seconds hardly move on a full core.

## Iteration speed
- Tool session cost: `cold compile × P(built) + calls × latency`. Measure via `just speed --tests --ci --session`.
- Staging CI target ceiling: <=10 minutes push-to-green ([CI performance](ci-performance.md)).

Whole-run CPU and wakeup rates require complete phase coverage for each metric. Measured zero counts. End VRAM uses the latest observed sample in any phase, including when the final phase has no data.
