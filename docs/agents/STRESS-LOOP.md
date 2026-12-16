# Stress loop

Fast optimization iterations; method in [performance method](PERFORMANCE.md), waiting rules in [long workloads](LONG-WORKLOADS.md).

## Iterate

- `just stress REF --lane NAME --profile bench-fast -- --quick` builds in a persistent per-name lane (incremental; about 1 minute warm). One lane per agent.
- `just stress-batch REF --switches a,b,c [--design pb|foldover|ofat] [--replicates N] [--metric cpu-s|instructions|cpu-per-frame] [--auto-foldover] -- STRESS_ARGS` screens several `opt!` switches at once: Plackett-Burman design, random order, an all-off center run per wave, at least 16 runs. `STRESS_ARGS` must be a mixed workload (`--quick`, `--only mixed|panel`); coverage-only modes are refused. `batch.md` gives each switch effect ± SE (default total wm+panel CPU s), lag p95 and PSS vetoes, and a verdict. Aliasing: `--auto-foldover` adds mirror rows when an interaction confounds a main effect.
- Host fit: `bench-stress` scales the mix you did not set toward `--quick` when MemAvailable, the memory cgroup limit or CPUs cannot hold it, printing one `auto-sized` line. Explicit flags win; `--no-fit` disables. `stress.md` and `batch.md` record the effective mix.
- Preflight: `stress-batch` first does one quick all-on run and stops with one reason (OOM, build error, no counters, no metrics); `--no-preflight` skips it. `batch.md` lists each failed run's cause.
- `just stress-batch --analyze DIR` rewrites the report of a finished batch.

## Noise

Quick runs vary: wm CPU s 3.5% (σ), per-frame CPU 8-15%, lag p95 15%, PSS 21%; judge total CPU seconds.

## Accept

`--metric instructions` and `stress-compare` also count wm and panel user instructions (perf); without perf (cloud), batch falls back to CPU s.

Iteration: total wm+panel CPU seconds in `--quick` gain at least 2% with batch R at least 16.

Confirmation, once per batch: release profile, full workload, 2 runs per side, same machine and session.

```
just stress BASE --runs 2
just stress HEAD --runs 2
just stress-compare --confirm BASE_DIR -- HEAD_DIR
```

`stress-compare` prints per process and phase: CPU, CPU per frame, CPU per commit, wakeups, lag p95, PSS, with verdicts by the micro rule (beyond 2× the larger half-IQR spread, at least 1%). Without `--confirm` it judges wm+panel CPU s; with it, wm and panel CPU per composed frame must each gain at least 2%.

Input lag p95 or PSS regressions veto in both. Push the batch only on `ACCEPT`.
