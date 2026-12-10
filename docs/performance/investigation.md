# Performance investigation — lookup only

Procedure for wm CPU, wake and memory work. Rules: [performance](performance.md). Report fields: [profiling](profiling.md), [diagnosis](diagnosis.md).

## Procedure

1. Pin: `git fetch origin main`, record the base SHA; every number carries SHA, renderer, build profile and scenario.
2. Measure before reading code: the bench suite's idle and interaction probes (`just bench-idle`, `just bench`; tools in `tools/bench` <!-- verify at S17 -->) on a `bench-idle` scenario (`empty`, `scale2-shm-30hz`, `callback-loop`, `desktop`) with smaps, strace or perf; interactions report frames, damage % of output, full-output frames and PSS delta per action. Tools that did not survive the port are listed in [migration](../migration-2026-12.md#c-dropped-benches-and-analysis). For interaction lag under load, `just bench-stress` runs ~100 windows (Firefox, Files, foot, scale-2 fillers) at 5120x1440 scale 1.15 through mouse focus sweeps, reorders, sends and toggles; it prints per-phase wall time, wm CPU and input roundtrip lag (p50/p95/max, hitches over 50 ms) and keeps the profile `report.md` in `.target/stress`. Compare a change against a base run on the same machine.
3. Attribute each cost to an owner before proposing a fix; see the table.
4. Research online before designing: best practices and techniques for this cost (web search, primary docs, papers) and how comparable projects solve it (pinned commit, file); choose the best fit for the measured cost and record source URLs and rejected candidates with the reason.
5. Freeze it: a gate that fails on the base (one number, base and candidate in the same run; a journey case or a bench-suite gate).
6. Fix; rerun the gate; report what the fix costs (wakes, faults, latency) next to what it saves.
7. Regression checks: `just lint`, crate tests, Rust journey cases `windows`, `hdr_identity`, `hdr_cursor` (nextest) and `just journey profile-gpu`, `just bench-idle`.
8. Report per finding: sources consulted, fixed, not done and why, settled as not a wm cost, listed below threshold, unverified on hardware.

## Attribution

| Question | Evidence | Reads as |
| --- | --- | --- |
| Which mapping holds the PSS | `/proc/PID/smaps` summed by mapping name, before and after the action | client pool (`r--s` memfd), driver library, malloc arena, `stilra:pixels` |
| Is it wm-owned heap | heaptrack live heap total (run by hand; the probe does not wrap it) | below the smaps heap growth means arena retention or driver threads, not a wm leak |
| Is a gauge resident memory | compare the gauge with smaps RSS of the same mapping | a gauge counts created size; pages exist only after first write |
| Which syscalls per turn | `strace -c` over a fixed time, divided by turns | calls that scale with turns or rows are the candidates |
| Where thread time goes | `perf` self time by function, stated as share of the wm thread and of a core | a large thread share can be a negligible core share |

## Known artefacts

- Stale base: numbers from a checkout behind `main` reported costs already removed. Re-measure after `git merge origin/main`.
- Leaked harness processes share binary text and lower PSS of the measured process; start from a clean process table and compare base and candidate in one run.
- Lavapipe: texture memory is host memory, `libLLVM` text pages in on first use (+5.7 MiB) and thread arenas grow (+4 MiB). A wm PSS growth limit under about 11 MiB after first GPU use is not reachable in the cloud; gate named classes instead (`stilra:pixels`, pool RSS).
- Recording adds profiler rings and the dump snapshot to PSS; the report lists them apart from growth.
- VM wake limits: `bench-idle scale2-shm-30hz` varied ±19 wakes/s and failed its limit on the base. Judge a change against a base run on the same machine, not against the stored limit alone.
- Parallel journey or bench runs starve each other; run one at a time.

## What did not work

- Fixing from a profile reading without a failing gate: no way to tell an effective change from noise.
- Acceptance targets set before attribution: the target included driver costs nobody could remove.
- Changes the cloud cannot exercise (real KMS flip, dumb-buffer lifetime, cursor plane, real GPU residency): add a gauge or trace event, state the hardware check, leave the behaviour.
- Trimming items under 1 % of a core or 1 MiB: list them with numbers, do not fix.

## Not verified on hardware

Pool release with real clients, dumb-buffer residency, and every CPU figure are lavapipe `bench-fast` numbers. Confirm with one owner profile from `main`.
