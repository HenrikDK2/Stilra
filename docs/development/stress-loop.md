# Stress loop

Screen and confirm optimizations on a cloud machine. Numbers are simulated ([measuring rules](measuring.md#rules)); use `--display sim` and sim counters.

## Screen and confirm

- **Iterate:** `just stress REF --lane NAME --profile bench-fast -- --quick`.
- **Batch screen:** `just stress-batch REF --switches a,b,c -- STRESS_ARGS` runs Plackett-Burman and adaptive ABBA blocks. `--metric instructions` needs `perf`. A lag p95 or PSS regression vetoes.
- **Confirm:** full release workload, 3 runs per side in one session: `just stress BASE --runs 3`, `just stress HEAD --runs 3`, then `just stress-compare --confirm BASE_DIR -- HEAD_DIR`.

Results:

- `unclear` is unproven. `INCONCLUSIVE` needs more runs on both sides. Missing evidence exits nonzero.
- `ACCEPT` can miss (3 quick runs a side) PSS +5%, middle-phase lag p95 +32% or slow round trips +17%.
- Lag uses middle-phase p95 and round trips over 50 ms. One phase leaves +45% doubt without overlap. Identical runs vary 14%, 7.5% and 20% (14 runs, one host).
- For slower frames read `compose p50 ms`: a full core hides them from CPU seconds.

Runs size to host RAM; pass `-- --quick` if memory runs out. `bench-stress` and `stress-batch` enable `test-switches`.

## Optimization switches

- Guard new paths with `stilra_sys::opt!("name")` (`opt_pick!`, `opt_active!`), tagged `// opt-switch: owner=NAME since=YYYY-MM-DD [hw-only|untested]`.
- Verify with `just opt-verify` (`STILRA_OPT=all STILRA_OPT_VERIFY=all`). Standard switches expire after 14 days (`just opt lint`); `hw-only` and `untested` exempt CI-unverifiable switches from expiry while still checking owner, date and registry.
- Release builds compile `opt!` on; never push an unmeasured switch.

## Iteration speed

A tool costs a session `cold compile × P(built) + calls × latency`; measure with `just speed --tests --ci --session`. Staging CI target: at most 10 minutes from push to green ([CI costs](ci-performance.md)).

## Scoring

Weights (`libs/support/score`): latency ×5, GPU ×4, VRAM ×3, CPU ×2, RAM ×1, input-to-photon ×5, frame pacing ×5, contention latency ×5, time to interactive ×4, client impact ×4, transitions ×3, idle cost ×3, memory growth ×2, other-process CPU ×2, other-process RAM ×1, disk I/O ×1, stilra-wm RAM ×4 while RSS exceeds 100 MiB. Power is out of scope.

Profile scores match libraries by path and processes by binary name, pairing same-name peers in PID order; tables keep display PIDs and per-capture weights. Higher-is-better costs measure the shortfall below the reference. Whole-run CPU and wakeup rates need every phase; a measured zero counts. End VRAM is the latest sample of any phase.
