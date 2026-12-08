# Performance audit

Every optimisation round starts with one audit agent. It measures the whole desktop, ranks the offenders, and writes a shared baseline plus one brief per worker. The lead then starts the workers. Workers never re-measure the baseline: everything they need to start, compare and gate is in the baseline directory and their brief.

The audit runs in two phases so that time goes where the costs are:

1. **Sweep** (target ≤2 h wall): every catalogue row once per sweep cell, 3 runs, to find candidates.
2. **Deep dive** (target ≤3 h wall): the top ~25 candidates by provisional impact get solo confirmation runs, profiles, heaptrack, syscall and protocol counts, and code-path tracing. Expensive tools run only here.

Save time on breadth, never on depth: a worker must be able to act on each top offender from its record and brief alone.

The audit is judged by how well workers can act on it. Every number needs:

- the command that produced it;
- the cell it belongs to;
- its spread;
- its artifact path;
- the code path it implicates.

## Setup

### Host

- **Cores:** the lead pauses optimisation agents, and journeys and builds from other agents wait until hand-off. The audit gets every physical core outside the owner's reserved pair, with SMT siblings: 6 of 8 here, CPUs 2–7 and 10–15. Run each measured process with `taskset` on fixed CPUs and record them. Use one physical core (both siblings) per measured process, and keep load generators on other cores.
- **Quiet check:** before each measurement block, record:
  - load average;
  - PSI (`/proc/pressure/{cpu,memory,io}`);
  - the top 5 processes by CPU;
  - free memory.

  Repeat the block if PSI `some avg10` exceeds 1% on CPU or IO.
- **Environment record** (`env.json`):
  - **System:** kernel, CPU model, microcode, governor (`scaling_governor`), boost state, THP mode, swap and zram.
  - **Graphics:** Mesa and RADV/lavapipe versions, GPU and VRAM, render node.
  - **Stilra:** Rust toolchain, base SHA, build profiles and flags.
  - **Session:** output sizes and scales, refresh, config hash.
  - **Storage:** filesystem types for `/nix/store`, `$HOME` and `/tmp`.
  - **Permissions:** `perf_event_paranoid` and `kptr_restrict`.
- **Privilege limits:** with `perf_event_paranoid=2`, `perf` samples user space of your own processes only. `bpftrace` and syscall tracepoints need root and are unavailable. Use `strace -f -c`/`-T`, `/proc/<pid>/{io,status,sched,schedstat,smaps_rollup,fdinfo}`, `perf stat -e task-clock,context-switches,cpu-migrations,page-faults,cycles,instructions,cache-misses,branch-misses` and trace spans instead. Record which tool measured each row.

### Builds

- One fixed base SHA, built once into the baseline directory:
  - `release`: the shipped profile, used for all timing and memory numbers;
  - `profiling`: release with `-C force-frame-pointers=yes` and line-table debug info, used only for `perf` and `heaptrack` call stacks;
  - `dev`: the journey binaries.
- Snapshot all three with `just bench-ram-snapshot <baseline>/bin/<profile>`. Workers pair their candidates against these exact binaries.
- Record wall time for each build: clean `cargo build --release --timings` (save the HTML), incremental after touching one leaf file in wm, panel and files, and `just check`. Slow builds slow every agent, so build time is ranked like any other offender.

### Persistence

- Baseline directory: `/var/tmp/stilra-perf/<sha>/`, readable by all agents.
- No call or context budget. Write every measurement to the baseline directory as soon as it exists, and keep `progress.md` (cells done, cells pending, open questions) current, so that context compaction loses nothing. Hand off only when the [completion rules](#completion) hold.

## Measurement catalogue

Sweep every row in every sweep cell before ranking anything. A cell is component × scenario × renderer × scale × effects × load. Skip a cell only with a written reason, such as "software only, by design". Default content, unless a row says otherwise: photo wallpaper, three real clients (foot, Files, Alacritty), effects as configured by default, 120 Hz grid.

- **Hangs:** give every run a timeout of 3× its expected wall time. A run that hits it becomes a skipped cell plus an unconfirmed correctness finding with its log; never wait on it or rerun it more than once.
- **Lanes:** at most 3 parallel lanes, each on its own physical core pair, so that sweep rows stay usable without solo reruns.

### Matrix axes

- **Components:**
  - **Compositor and wm package:** wm, wallpaper, screenshare portal, calibrate.
  - **Shell:** panel, stilra-notify, osd, seek/launcher, greeter, lock, polkit-auth, screenshot editor.
  - **Apps:** files, image-viewer.
  - **External clients the owner runs:** foot, Alacritty, Firefox, Thunderbird, Discord, Steam (XWayland), wherever the sandbox can launch them. Otherwise use the nearest fixture, and record which. Measure only what Stilra costs while they run (compositor, XWayland bridge, shell); their own startup, CPU and memory are out of scope.
- **Renderers:** software and Vulkan (RADV on the host GPU; lavapipe only for the headless check). Without a render node (cloud containers), simulate Vulkan with lavapipe: `WM_VK_RENDER_NODE=0` and `VK_DRIVER_FILES` set to Mesa's `lvp_icd*.json` (journey sessions fall back to this when `/dev/dri` is empty). Lavapipe runs shaders on the CPU, so its GPU time and frame latency do not stand for RADV; use it for paired base-vs-candidate comparisons of host-side costs (staging copies, uploads, submit, startup, idle PSS) and for correctness, and mark those rows `lavapipe`. GPU-time claims still need RADV on the owner's host, which the lead runs after merge.
- **Outputs:** 5120x1440 only, the owner's single output.
- **Sweep cell defaults:** scale 1, effects on, idle host. Add the other axis values only where they change the code path:
  - **Scales 1.15 and 2:** compose, video, effects and text rows (fractional paths and scaling filters).
  - **Effects off:** the effects and compose rows, to attribute effect cost.
  - **Loaded host** (two spin workers on the measured core pair): game, input and compose rows.

### 1. Frame time and composition

- **Tools:** `just bench --area compose|video|effects|resize|swipe|churn --full`, `scripts/bench/bench-compose-stages`, `bench-frame-profile`, `bench-animations --sandbox`, `stilra-profile scenario`.
- **Metrics:**
  - per frame: compose CPU µs per stage, GPU µs per pass from Vulkan timestamps, fence wait, submit-to-flip;
  - missed deadlines per 1,000 frames;
  - damaged pixels against painted pixels (overdraw ratio);
  - p50, p99 and max.
- **Scenarios:** static desktop with cursor motion, typing, terminal scroll, video at native size and at scale 1.5, wallpaper fade, open/close/retile animations, workspace switch, Mod+W overview with pointer sweep, float drag and resize, tile-preview drag, dock preview hover, dashboard open, notification burst (20 toasts), Seek open/type/dismiss.
- **Derived:** for each stage, `cost × frequency` from the [usage profile](benchmarks/usage-profile.md), giving CPU-ms per owner hour.

### 2. Input latency

- **Tools:** `scripts/bench/bench-input` (keyboard, relative, touchscreen, tablet, drag), `bench_latency.py`, `--area input|game|xwayland`, with `--input-trace` where supported.
- **Metrics:** for each device:
  - evdev write → wm receipt → client receipt → client commit → compose → flip, as p50/p99 per segment;
  - the same over XWayland (`xwayland_key_delivery`, `xwayland_motion_delivery`);
  - pointer motion → cursor-plane update;
  - key → visible glyph in foot (input-to-photon).
- **Load:** idle and loaded host, effects on and off.

### 3. Application and session startup

- **Session:** greeter visible → login → wm ready → panel first frame → wallpaper shown → dashboard usable → autostart apps mapped (`bench_startup_desktop.py`, `--area startup --full`). Record the critical path and which component gates "desktop usable".
- **Per component** (every component above, plus Files on home with 50k entries and Files sorted by Size), split into phases:
  - process exec → `main`: dynamic loader time with `LD_DEBUG=statistics`, page faults;
  - `main` → Wayland connected (registry roundtrips counted);
  - first configure → first buffer committed → first usable frame (input accepted, content final);
  - fonts, icons, themes, MIME and desktop-entry loading, as separate spans.
- **Cold vs warm:**
  - **Warm:** second launch.
  - **Cold:** fresh private `XDG_CACHE_HOME`/`XDG_STATE_HOME`, plus the binaries' and shared libraries' pages evicted from page cache with `posix_fadvise(POSIX_FADV_DONTNEED)` on each mapped file. This works unprivileged. Verify it took effect with `mincore` residency before and after.
  - Also measure the Mesa shader cache fresh vs primed for Vulkan.
- **Per launch:** bytes read (`/proc/<pid>/io` `read_bytes`/`rchar`), files opened (`strace -f -e trace=openat,statx,newfstatat -c`), `mmap` count, peak RSS during startup.

### 4. CPU

- **Busy CPU:** per process CPU seconds per wall second for each scenario in sections 1–3, from `/proc/<pid>/stat` deltas, with threads split via `/proc/<pid>/task`.
- **Profiles:** `perf record -F 999 -g --call-graph dwarf` on the `profiling` build, deep dive only: each candidate's scenario, plus wm, panel and Files at idle and typing. Save `perf.data`, folded stacks, and a flame graph SVG (inclusive and self).
  - Make differential flame graphs between pairs of scenarios: idle vs cursor motion, typing vs idle, effects on vs off.
- **Counters** (deep dive, when a profile points at memory or branch stalls): `perf stat` IPC, cache misses per kilo-instruction, branch misses, migrations, context switches per frame.
- **Idle CPU:** every process over 60 s idle; it must be zero.

### 5. Wakeups and energy

- **Wakeups:** voluntary and involuntary context switches per second per process (`/proc/<pid>/status`, `schedstat`) at idle (10 s and 60 s), static share, a hidden or occluded window animating, and a minimized video.
- **Bench areas:** `--area idle|energy|energy-idle`.
- **Attribution:** attribute each wakeup to its fd or timer, from trace spans or `strace -f -T -e trace=epoll_wait,poll,timerfd_settime,futex,nanosleep,clock_nanosleep`.
- **Targets:** zero idle wakes; one wake per frame while animating.

### 6. Memory

- **Process memory:** PSS, USS and RSS for each process in each scenario, split into anon, file, shm, DRM/GPU and swap from `smaps_rollup`, mapping names from `smaps` (`just bench-ram`, `bench_proc_memory.py`, `bench_files_ram.py`, `bench_wallpaper_ram.py`).
- **Heap:** `heaptrack` on the `profiling` build over startup + scenario + idle, deep dive only: every RAM or allocation candidate, plus wm, panel and Files. Report:
  - peak heap;
  - retained heap at idle;
  - leaked bytes;
  - allocations per second and per frame or event, with the top 20 allocation sites by count and by retained bytes;
  - temporary allocations, freed within the same function call;
  - fragmentation: RSS minus live heap (`malloc_info`, or `release_unused_heap` before/after).
- **GPU memory:** `VK_EXT_memory_budget` heap usage, DRM fdinfo `drm-memory-*`, staging and texture bytes held per surface.
- **Growth:** a 15-minute scripted mixed session (open/close 50 windows, 200 notifications, 20 Files navigations, 10 screenshots, wallpaper slideshow). Sample PSS every 30 s and report the slope in KB/min per process.
- **Scaling:** PSS with 1, 10 and 50 windows; 0, 100 and 1,000 notifications in history; Files at 1k, 10k and 50k entries.

### 7. GPU

- **Per pass:** timestamps for blur, effects, composition, uploads and overview, at each scale.
- **Uploads:** upload bytes per frame and per second for each scenario; texture creations per second; pipeline and shader creation time, cold and primed.
- **Utilisation:** GPU busy % from fdinfo engine time. Estimate bandwidth as bytes read and written per frame (texture sizes × passes).
- **Formats:** format and modifier per scanout and per texture; direct-scanout and plane hit rate (`bench-planes`, `bench-zero-copy`, `bench-underlay`).

### 8. IO and disk

- **Per process, per scenario:** `read_bytes`, `write_bytes`, `cancelled_write_bytes`, `syscr`, `syscw` from `/proc/<pid>/io`.
- **Writes and syncs:** fsync/fdatasync/rename counts (`strace -c`). List every file written during normal use, with size and frequency: config, state, caches, thumbnails, profiles, logs.
- **Files:**
  - directory listing of 1k, 10k and 50k entries: syscalls per entry (`getdents64`, `statx`), time, bytes read;
  - folder-size walk;
  - thumbnail generation and cache hits;
  - inotify watches held;
  - copy/move/trash and extraction throughput (`just bench-files`, `bench-files-compress`, `bench-files-extract`).
- **Startup IO:** opened files and bytes per component (section 3). Duplicate reads of the same file across components count as an offender: fonts, icons, MIME, desktop entries.
- **Logging:** bytes per hour to stderr and journald at default verbosity.

### 9. Syscalls and IPC

- **Syscalls:** `strace -f -c` profile for each component at idle and typing in the sweep, and per candidate scenario in the deep dive: calls per frame, per key and per pointer event. Flag calls the [hot-path rules](coding-guidance.md#performance) forbid, such as blocking IO, allocation-heavy calls and redundant flushes.
- **Wayland:** messages per second each way per client (`WAYLAND_DEBUG=1` counted by interface and request); startup roundtrips; buffer attach/release cadence; frame-callback rate for hidden and occluded surfaces.
- **D-Bus:** messages per second and per action (`busctl capture` or `dbus-monitor --pcap` in the sandbox bus): notifications, MPRIS, portal. Count startup method calls per component.
- **Child processes:** spawns per action (thumbnailers, helpers), with exec time.

### 10. Build

- **Build:** clean and incremental times from [builds](#builds); the 20 slowest crates from `--timings`; time of `just lint` and `just check`.

### 11. Journeys

- **Timings:** `JOURNEY_TIMING=1 just journey` on the dev snapshot, all cases, both renderers, 1x and 2x captures (`--captures <baseline>/captures`).
- **Runs:** 3 full-suite runs. Per case and step: median and max duration; failure rate and failure messages; sandbox start → greeter → session-ready time; time spent waiting per wait kind (frame, log line, protocol event, process exit).
- **Critical path:** the longest-first schedule across the 6 slots, and the cases that bound wall time.

## Statistics

- **Runs:** discard warm-up runs (first launch, first frame after map, shader compilation), unless the row measures cold behaviour.
- **Repeats:** 3 runs per sweep row; at least 5 solo runs (one lane, PSI recorded) per ranked offender; at least 8 alternating pairs for any before/after comparison. Report median, p99, min, max, IQR and n.
- **Noise:** call a difference real only when its bootstrap 95% CI of the median difference excludes zero and it exceeds both 2% and the row's own run-to-run IQR. Record each row's minimum detectable effect so that workers know which gains the row can show.
- **Clocks:** use one clock domain per row (`CLOCK_MONOTONIC` trace timestamps). Never mix wall-clock and monotonic sources.
- **Outliers:** keep them, and report max separately. Investigate any run beyond 3× IQR: environment, or a real stall.

## Analysis depth

The audit is a search for the largest costs, not a list of the first ones found. Apply all of these:

- **Two views per profile:** read top-down (inclusive) to find expensive subsystems and bottom-up (self) to find expensive leaves. Group the leaves by shared callers: many small sites that reach one helper count as one offender. Typical shared costs: allocation, `format!`/logging, hashing, conversion, copying, locking, syscalls.
- **Every hot path end to end:** trace from source to sink (input, protocol, state, render, present), listing every copy, format conversion, allocation, syscall, wakeup and recomputation of unchanged input. Name the first wasteful step as `file::function`, not the symptom.
- **Across dimensions:** a function hot in CPU and in allocation, or one startup span that also dominates IO, is a single offender with the costs combined.
- **Scaling:** for every scenario with a count axis (windows, notifications, entries, outputs), fit cost against n. Flag anything super-linear, and anything linear where a constant is achievable.
- **Unchanged input:** for each scenario, check that idle frames, repeated identical commits and unchanged metadata cost a lookup and emit nothing.
- **Anti-pattern sweep:** grep the hot modules for allocation in loops, `clone()` of large data, `Vec` growth without capacity, `collect` into temporaries, `HashMap` with the default hasher on hot paths, `Mutex` on the main thread, per-event `format!`, logging on hot paths and redundant flushes. Confirm each hit with a profile before ranking it.
- **Research cross-check:** map each offender to a technique in the [optimisation research](research/2026-12-08-advanced-optimisation.md) and the [representation rules](coding-guidance.md#representation-and-resource-rules), or state that none applies.
- **Previous rounds:** read the leftovers in recent `perf/*` commit messages and the worker status files from the previous audit. Re-measure each claimed gain and carry forward items that remain open.

## Completion

The audit hands off only when all of these hold:

1. Every sweep cell is measured or listed as skipped with a reason, and every top-25 candidate went through the deep dive.
2. Every ranked offender repeats across at least 5 runs and passes the noise rule. Unconfirmed findings go to a separate list with what is needed to confirm them.
3. **Saturation:** the last 3 scenarios explored added nothing to the top 20. Name them.
4. Each dimension (sections 1–11) has its own top 10, or a stated reason it has fewer.
5. Every top-20 offender has a first wasteful step at `file::function`, an owner module, an estimated gain range and a candidate technique.
6. A reviewer can rerun any number in the report from its recorded command alone.

## Ranking

- **Normalise each offender to owner-visible units:**
  - frame-time ms over the 8.33 ms budget at p99;
  - input latency ms at p99;
  - CPU-ms per owner hour (`cost × frequency` from the usage profile);
  - MB resident at steady state;
  - startup ms on the login critical path or on app launch;
  - wakeups per idle hour;
  - disk MB written per hour;
  - GPU-ms per hour;
  - journey seconds of suite wall time;
  - agent build minutes per day.
- **Score:** `impact = normalised cost × reach`, where reach is the share of the owner's session that the cell represents. Use confidence (high, medium or low) to break ties and to flag items that need more measurement.
- **Merge order** across dimensions, by what the owner notices:
  1. jank and input latency;
  2. RAM pressure (the owner runs pinned);
  3. login and app startup;
  4. CPU and energy;
  5. GPU;
  6. disk and IO;
  7. journey and build speed for agents.

  Inside one class, order by impact.

## Output

### Baseline directory

```
/var/tmp/stilra-perf/<sha>/
  README.md          area -> files, commands, cores, how to pair
  env.json           host and build environment
  progress.md        coverage status, kept current during the audit
  bin/{release,profiling,dev}/   snapshot binaries
  bench/<area>.jsonl              raw bench rows, one file per area
  latency/  startup/  memory/  gpu/  io/  syscalls/  ipc/  build/
                                  raw data per section, named <component>-<scenario>-<renderer>-<size>-<scale>.*
  profiles/<component>/<scenario>/{perf.data,folded.txt,inclusive.svg,self.svg,diff-*.svg}
  heaptrack/<component>-<scenario>.zst
  journeys/{timings.jsonl,flakes.jsonl,critical-path.md}
  captures/<case>/<renderer>-<scale>-<name>.png
  offenders.json     every offender, schema below
  status/<offender-id>.md   appended by workers: change, measured gain, state
```

### Offender record (`offenders.json`)

Each entry:

- **Identity:**
  - `id` (stable, for example `wm-shm-commit-copy`);
  - `title`;
  - `dimensions`;
  - `cells`.
- **Baseline:**
  - `baseline`: metric, unit, median, p99, IQR, n, minimum detectable effect, artifact paths;
  - `command`: the exact rerun command, with cores and environment;
  - `scaling`: if measured, the cost against n.
- **Cause:**
  - `call_path`: from the entry point to the first wasteful step;
  - `evidence`: inline text, so a worker needs no tool to start: the top 10 inclusive and self frames with percentages, the top heaptrack sites, the syscall or protocol counts, and the exact scenario steps that trigger the cost;
  - `history`: earlier attempts at this cost from `perf/*` commits and `status/*.md`, with their outcome and why they lost;
  - `first_waste`: `file::function`, with the reason.
- **Fix:**
  - `technique`: the candidate approach, with its research or rules reference;
  - `estimate`: gain range in normalised units;
  - `confidence`;
  - `risk`: visual (needs owner approval?), correctness or protocol risk.
- **Ownership and verification:**
  - `owner_paths`: the module paths that would change;
  - `verify`: journeys and bench rows (`bench-gate` row labels) that must stay green or improve;
  - `depends_on`: other offender ids that must land first.

### Report

`docs/research/<date>-performance-audit.md`. Sections, in order:

1. Summary: the top 20 merged, one line each, with normalised impact.
2. Per-dimension top 10s.
3. Coverage table and skipped cells.
4. Scaling curves.
5. Unconfirmed list.
6. Saturation evidence.
7. Calibration: the previous round's estimates against measured gains.
8. Worker briefs.
9. Successor queue: offenders ranked 21–60 with full records, grouped by owner, so that the lead starts successors from it without a new audit.

### Worker briefs

One brief per disjoint ownership area. Group offenders by owning module so that no two workers share paths. If an offender spans owners, split it into slices with an agreed API and name both sides, as the shm direct-read split did. Each brief follows this template:

- **Area and owned paths.**
- **Ranked offenders:** ids from `offenders.json`, with their baseline numbers and normalised impact.
- **Cores:** fixed CPUs (disjoint physical cores per worker).
- **Pairing command:** paired against `bin/release`, at least 8 pairs, with the exact `bench-ab`/`bench-gate`/`bench-ram` invocation and row labels.
- **Profiles to read first:** flame graphs, heaptrack and traces, by path, with each offender's `evidence` excerpt copied in.
- **Prior attempts:** each offender's `history`, so that rejected techniques are not retried without a new reason.
- **Entry points** (`file::function`) and the first wasteful step for each offender.
- **Techniques to try, in order,** with references.
- **No-visible-difference bar** ([research](research/2026-12-08-advanced-optimisation.md#how-to-verify-no-visible-difference)) and any owner-approval gate.
- **Journeys to run after each batch,** with their baseline durations and captures for comparison.
- **Cross-agent contracts and dependencies.**
- **Stop rule:** when the list is exhausted or a gain falls below the row's minimum detectable effect, report and stop.

### Journey-speed brief

Always present. It owns `scripts/journey/`, the harness and `scripts/dev/sandbox`, and contains:

- ranked slow cases and steps, each with its share of suite wall time and its position on the critical path;
- waits that block on the wrong event, with the right event named;
- setup repeated across cases, with a shared-fixture proposal;
- sandbox and session startup cost per run, split by phase;
- product startup costs that journeys pay, routed to the owning worker as offenders;
- flakes, with failure rate, message and suspected race.

Target: full suite under 60 s on the shared slots, with zero flakes in 5 runs. The worker measures only its candidate suite runs and compares them with `journeys/timings.jsonl`.

### Hand-off

Commit the report and hand off with `just handoff-ready`. Briefs live in the report; only the lead starts agents.

## Workers

- Read `README.md`, your brief, its offender records and the referenced profiles before writing code. Never run baseline journeys or benches; the baseline directory holds them.
- Measure only candidates, paired against `bin/release` on your cores with the brief's command. Gate with `just bench-gate <baseline row file> <candidate>` on the brief's row labels.
- If the base moves under you, rerun only the affected baseline rows with the snapshot recipe, and record that.
- Batch 3–6 changes per paired run. Hand off each green batch and continue down the list. At budget, commit the ranked leftovers.
- After each batch, append to `status/<offender-id>.md`: the commit, the measured gain with CI, and the state (done, partial, rejected, with reason). If a gain is off the estimate by more than 2×, say why; the next audit recalibrates from these files.
- A new offender found while working goes to `status/new-<id>.md` with the same fields as an offender record. The lead routes it.

## Lead

- Start an audit before every optimisation round; when workers' lists are exhausted; and after a large base change, such as a renderer, architecture or toolchain change.
- Before the audit starts, finish or pause optimisation agents. Bug-fix agents may keep reading and editing, but hold journeys and builds until the audit hands off.
- Review the hand-off against [completion](#completion). Reject it for missing cells, too few runs, missing commands, a top list drawn from few scenarios, or offenders without `file::function`.
- Start one worker per brief at once on disjoint cores, plus the journey-speed worker on the shared slots. Route `status/new-*` findings to the owning worker.
