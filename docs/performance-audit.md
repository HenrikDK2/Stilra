# Performance audit

A performance round starts with one audit agent. It measures the whole desktop, ranks offenders and writes worker briefs plus a shared baseline. Only then does the lead start workers on the ranked areas. Workers reuse the baseline and never re-measure it.

## Audit agent

### Setup

- Quiet host. The lead pauses other bench and optimisation agents. The audit gets every physical core outside the owner's reserved pair, with SMT siblings: 6 of 8 here, CPUs 2–7 and 10–15. Journeys and other agents wait until it hands off; see [lead dispatch](lead.md#dispatch).
- One fixed base SHA. Build release and dev once. Snapshot the binaries with `just bench-ram-snapshot <baseline>/bin`; later paired runs use these binaries as the baseline side.
- Baseline directory: `/var/tmp/stilra-perf/<sha>/`, outside every worktree so all agents can read it.
- No call or context budget: coverage matters more than speed. Keep working through context compaction; persist measurements and the coverage table in the baseline directory as you go so nothing depends on context. Hand off only when the depth rules below are met.

### Matrix

Measure every cell before ranking anything. Record skipped cells, each with a reason.

- **Components:** wm, panel, files, image-viewer, stilra-notify, osd, portal, wallpaper, seek, greeter, lock, screenshot, polkit, launcher.
- **Variants:** both renderers; 1920x1080 and 5120x1440; scales 1, 1.15 and 2; effects on and off.
- **Scenarios:**
  - **Startup and idle:** cold and warm startup to first usable frame; idle at 10 s and 60 s.
  - **Input:** typing in foot; pointer motion; window drag and resize.
  - **Content:** video at native size and at scale 1.5; scrolling in a browser-like client.
  - **wm actions:** open, close and retile animations; workspace switch; Mod+W overview; Seek open and dismiss.
  - **Panel:** dock previews; dashboard; notification burst.
  - **Files:** a large folder (200k files) and Details sort by size; thumbnails; image viewer.
  - **Capture:** screenshot, screen share and capture.
  - **Long session:** 30 minutes of mixed use, to check for growth.
- **Tools:**
  - **Existing benches:** `just bench` areas (`just bench-help`), the bench scripts in [benchmarks](benchmarks/README.md#scenarios), `just bench-ram`, `just bench-files`, `just bench-panel-blur`, `stilra-profile scenario` reports ([profiling](profiling.md)).
  - **Sampling and tracing:** `perf record -g --call-graph dwarf` per process, `perf stat` (cycles, instructions, cache misses, context switches), `perf sched` and `bpftrace` for wakeups and syscalls, `strace -c` for syscall mix.
  - **Memory:** `heaptrack` for allocation sites and retained heap; per-mapping PSS (anon, file, shm, DRM) as in [profiling memory](profiling.md#memory).
  - **GPU and size:** Vulkan timestamps and upload bytes per frame; `just size` for binary size.
  - **Journeys:** journey step timings from `JOURNEY_TIMING=1`.

### Depth rules

The first hotspot found is usually not the biggest. The audit is complete only when all of these hold:

- **Coverage:** every matrix cell is measured or listed as skipped.
- **Both views per profile:** read top-down (inclusive) and bottom-up (self). Many small sites that share one helper count as one offender: per-event allocation, logging, `format!`, hashing, conversions, copies.
- **Repeat and noise:** for each offender, check that it repeats across 3 runs and is not machine noise; report run-to-run spread. Unconfirmed items stay in an "unconfirmed" list and are not ranked.
- **Causes:** trace each hot path from source to sink: copies, conversions, allocations, syscalls, wakeups and redundant work on unchanged input. Name the first wasteful step, not the symptom.
- **Saturation:** keep exploring until 3 further scenarios add nothing new to the top 15. List those scenarios.
- **Comparison:** for wm rows, compare with sway or niri measured in the same sandbox where feasible, and with targets in [coding guidance](coding-guidance.md#performance) (8.33 ms frame at 120 Hz, zero idle wakes, permanent RAM budget).
- **Research:** check every offender against the [optimisation research](research/2026-12-08-advanced-optimisation.md). Mark the technique that applies, or say none.

### Ranking

Score each offender as:

- `impact = cost × frequency × reach`.
  - **Cost:** ms, MB, wakeups, bytes or µs per event.
  - **Frequency:** per frame, per event, per startup or once.
  - **Reach:** share of the owner's normal session ([usage profile](benchmarks/usage-profile.md)).
- Rank separately for frame time p99, CPU per second, RAM (PSS), GPU time and bandwidth, startup, idle wakeups and journey wall time. Then merge into one list ordered by what the owner would notice.
- Each entry has:
  - the measured numbers with their artifact paths and the exact command that produced them;
  - confidence and spread;
  - the suspected first wasteful step, as `file::function`;
  - the owning module;
  - the estimated gain and the no-visible-difference risk.

### Output

- Report: `docs/research/<date>-performance-audit.md`. It holds the coverage table, the merged ranking, per-dimension rankings, the unconfirmed list, saturation evidence and the reference comparisons.
- Baseline directory (`/var/tmp/stilra-perf/<sha>/`): binaries, bench JSONL, profiles, heaptrack snapshots, journey timings, 1x and 2x journey captures of every case, and a `README` mapping each worker area to its files and commands.
- Worker briefs, one per disjoint ownership area. Group offenders by owning module so that no two workers share paths. Each brief carries:
  - its offenders, ranked;
  - the baseline paths and numbers;
  - the candidate command with fixed cores (paired against the snapshot binaries, at least 8 pairs);
  - targets, entry points and journeys to rerun;
  - any visual risk that needs owner approval.
- One journey-speed brief, always present. It works from the baseline journey timings and owns `scripts/journey/` and the harness. It covers:
  - ranked slow cases and steps, each with its share of the full-suite wall time and the critical path through the slots;
  - waits that block on the wrong event;
  - setup repeated across cases;
  - product startup costs that journeys pay, routed to the owning area's brief;
  - flakes, with failure rates.

  Target: full suite under 60 s on the shared slots. The worker measures only its candidate suite runs against the baseline timings.
- Hand off the report commit with `just handoff-ready`. Put the briefs in the report, not as agents: only the lead starts agents.

## Workers

- Start from the brief, not from a fresh profile. Never run baseline journeys or benches; read the baseline directory. Run only candidate measurements, paired against the snapshot binaries on the brief's cores.
- If the base moves under you, rerun only the affected baseline rows, using the snapshot recipe, and record that you did.
- Batch 3–6 changes per paired run, hand off each green batch and continue down the ranked list. At budget, commit the ranked leftovers.
- If a measured gain differs from the brief's estimate by more than 2x, report it in the commit. The next audit recalibrates.

## Lead

- Start the audit before every optimisation round, and when workers' ranked lists are exhausted or the base has moved substantially, such as a renderer or architecture change.
- Before the audit starts, finish or pause running optimisation agents. Bug-fix agents may keep reading and editing but hold journeys and builds until the audit hands off.
- When the audit is handed off, review its coverage and depth against the rules above. Reject a shallow audit: missing cells, single runs, or a top list drawn from one scenario.
- Then start one worker per brief at once, each on disjoint cores.
