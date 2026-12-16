# Stress loop

[Method](PERFORMANCE.md), [waiting](LONG-WORKLOADS.md).

## Iterate

- `just stress REF --lane NAME --profile bench-fast -- --quick` builds in a persistent per-name lane. One lane per agent.
- `just stress-batch REF --switches a,b,c [--design pb|foldover|ofat] [--replicates N] [--metric cpu-s|instructions|cpu-per-frame] [--auto-foldover] [--target-se PCT] [--max-runs N] [--max-minutes M] -- STRESS_ARGS` screens `opt!` switches: Plackett-Burman in random order, an all-off center run per wave, 16+ runs. `STRESS_ARGS`: a mixed workload (`--quick`, `--only panel`).
- Adaptive stage (`--target-se` 3%, 0 disables; budget 64 runs, 90 minutes): switches within 1 to 2 SE get ABBA blocks until resolved or the budget ends; the report prints the budget used.
- `batch.md` pools screening and paired runs (robust log ratios) per process: wm, panel, total CPU; wm steady-state PSS, RSS, lag (median after warm-up) and worst-phase PSS and lag. Each switch is judged on the process whose hit counters it moves, with a 95% CI. Tiers: `gain` / `regression` (beyond 2 SE and 1%); `likely gain` / `likely regression` (1 SE and all judged metrics the same way, or paired p below 0.1); `neutral`; `not exercised`. A regression vetoes.
- Host fit: `bench-stress` shrinks the unset mix toward `--quick` when the host is too small (`--no-fit` disables).
- Preflight: one quick all-on run stops with one reason; `--no-preflight` skips it. Failed runs get a cause.
- `--auto-foldover` de-aliases interactions; `just stress-batch --analyze DIR` rewrites a report.

## Noise

Quick runs: wm CPU s 3.5% (σ), per-frame CPU 8-15%, lag p95 15%, PSS 21%.

## Accept

`--metric instructions` counts user instructions (perf); without perf batch uses CPU s.

Iteration: wm+panel CPU seconds in `--quick` gain at least 2%, batch R at least 16.

Confirm once per batch: release profile, full workload, 2 runs per side, same session.

```
just stress BASE --runs 2
just stress HEAD --runs 2
just stress-compare --confirm BASE_DIR -- HEAD_DIR
```

`stress-compare` prints per process and phase CPU, wakeups, lag p95, PSS, judged beyond 2× the larger half-IQR spread and 1%. `--confirm` needs wm and panel CPU per composed frame each to gain 2%; otherwise it judges wm+panel CPU s.

Lag p95 or PSS regressions veto. Push only on `ACCEPT`.
