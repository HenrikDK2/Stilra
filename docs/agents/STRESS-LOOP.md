# Stress loop

Fast optimization iterations. Method is in [performance method](PERFORMANCE.md); waiting rules are in [long workloads](LONG-WORKLOADS.md).

## Iterate

- `just stress REF --lane NAME --profile bench-fast -- --quick` builds in a persistent lane: one worktree and `.target` per lane name, rebuilt incrementally. A warm iteration builds in about 1 minute instead of 20. Use one lane per agent.
- `just stress-batch REF --switches a,b,c [--design pb|foldover|ofat] [--replicates N] [--metric cpu-s|cpu-per-frame] -- STRESS_ARGS` screens several `opt!` switches at once: a Plackett-Burman design in random order, an all-off center run per wave, at least 16 runs, `--opt MASK` on every run. `batch.md` gives each switch effect ± SE for the metric (default total wm+panel CPU s) plus the lag p95 and PSS veto metrics, with a verdict: gain, regression, neutral or not exercised (zero hits). Switches sharing a file can alias: rerun with `--design foldover`.
- `just stress-batch --analyze DIR` rewrites the report of a finished batch.

## Noise

Eight identical quick runs: wm CPU s varies 3.5% (σ), wm CPU per frame 8%, panel CPU per frame 15%, input lag p95 15%, PSS 21%. Quick-mode per-frame metrics cannot show a 2% gain, so iterations judge total CPU seconds.

## Accept

Iteration: total wm+panel CPU seconds in `--quick` gain at least 2% with batch R at least 16.

Confirmation, once per batch: release profile, full workload, 2 runs per side, base and head on the same machine in the same session.

```
just stress BASE --runs 2
just stress HEAD --runs 2
just stress-compare --confirm BASE_DIR -- HEAD_DIR
```

`stress-compare` prints per process and phase: CPU, CPU per frame, CPU per commit, wakeups, lag p95, PSS, with verdicts by the micro rule (beyond 2× the larger half-IQR spread and at least 1%). Without `--confirm` it judges wm+panel CPU s; with it, wm and panel CPU per composed frame must each gain at least 2%.

Input lag p95 or PSS regressions veto in both. Push the batch only on `ACCEPT`.
