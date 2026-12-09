# Profile the desktop

- Run `stilra-profile record 30s` inside the session and reproduce the interaction. `start`, `status`, `stop` control manual capture; `--perf` enables call stacks.
- `scenario --workload NAME [--step]` records guided phases; match workload labels and interactions. `record` and `start` also accept `--workload`.
- `diff BASELINE CANDIDATE` compares p99 and misses; `gate BASELINE CANDIDATE` returns 0 clean, 1 regression, 2 invalid evidence. Default threshold 5%, ≥100 frames/output; override `--max-regression-percent`, `--min-frames`. Diff returns 0 for valid pairs, 2 invalid. Match boot, renderer, geometry, scale, refresh, config, mode and duration; build IDs may differ.
- `record`, `stop`, `scenario`, `bisect` and the dump shortcut also write one private (0600) `~/stilra-profile-<stamp>-<id>.zip` with the whole capture dir, window-trimmed stilra logs, system/GPU/config info and user journal/kernel lines; the path is printed (and notified), newest 5 kept, warns above 200 MiB. Upload that zip. `--no-zip` (dump: `STILRA_PROFILE_NO_ZIP=1`) skips it.
- Captures live under `$XDG_STATE_HOME/stilra/profiles/` (default `~/.local/state/stilra/profiles/`). Review private app, window, path and symbol data before sharing.
- Read `report.md` **At a glance** first: ranked findings with culprit, root-cause class, code entry points and missing evidence ([diagnosis](diagnosis.md)); `python3 scripts/profile/evaluate.py` checks it against a defect corpus. Then `report.md` for findings, `report.json` for distributions, `collector.evidence.json` for coverage. Open `trace.json` in [Perfetto](https://ui.perfetto.dev). Keep raw component traces, `frames.jsonl`, `session.json`, `capture.json`, `samples.jsonl` and optional perf data; rebuild with `stilra-profile report DIR` after raw changes.

## What the recording measures
- Spans/counters use Linux monotonic time; stage durations can overlap. Observed presentation excludes hardware input and panel scanout. Missing evidence is unknown, not zero. Separate CPU preparation, GPU completion, deadline causes, presentation slip and stale content.
- `STILRA_PROFILE=1` enables continuous startup recording; `STILRA_PROFILE_RING_MIB` sets 1–256 MiB/process (default 128 for the wm, 16 for other processes; lanes grow in 16 MiB chunks as events arrive). Dumps snapshot retained events without stopping; new captures clear history. Lost/overwritten events, exhausted lanes or mismatched clocks/windows invalidate dependent comparisons. F12 can save partial evidence.
- Count actual presentations, applied surface generations and observed commit-to-present latencies. Nested uses host monotonic feedback where available.
- Resource samples every 2 s and at boundaries cover wm, registered components and same-user session clients. CPU percent is relative to one core; deltas require both endpoints; peak is highest observed sample.
- Voluntary context-switch deltas proxy wakeups; actual waker attribution requires scheduler events. Run-queue wait uses schedstat. Idle intervals exclude presentation activity. Sum nonnegative DRM engine deltas; engines may overlap and shared GPU memory may be counted multiple times.
- `stacks.md` and `stacks.evidence.json` report sampled CPU/off-CPU stacks. Use matching `NIX_DEBUG_INFO_DIRS` debug outputs (`lib/debug`); unsupported perf sources retain diagnostics.

## Idle budget (CPU and wakeups)
- Profile key: with `STILRA_PROFILE=1` the whole session is recorded and the key saves everything so far (limited by the trace ring until disk streaming lands). Without it the key records the next 30 s (banner at start, banner and notification when saved); pressing again saves early. Recording stops once saved.
- In-process CPU sampler (`stilra_sys::perf`, `trace/profile/cpu.rs`): `perf_event_open` task-clock, 199 Hz (`STILRA_PROFILE_CPU_HZ`, `STILRA_PROFILE_CPU=0` off), one small ring per thread, kernel frame-pointer walk. Samples exist only while a thread burns CPU, so an idle process yields none and no timer runs. Needs `perf_event_paranoid` ≤ 2; otherwise `*.cpu.json` `status` says `unavailable: …` (no signal-based fallback yet). Threads started later are covered at the next refresh (poll timeout 10 s or a ring watermark).
- `wm.cpu.json` / `<component>-<pid>.cpu.json`: raw addresses, deduplicated stacks, executable map, per-thread CPU time, samples `[time_ns, tid, stack, source_token]` (≤200k rows). Handlers of ≥100 µs are kept as intervals, so a sample inside one carries the wakeup source token (name in `*.wakeups.json`); other samples are grouped by thread.
- `report.md` **Idle budget**: top functions (self/total, `file:line`, nearest in-repo caller) overall and per wakeup source; wakeups/s by source with the `Timer::set`/`set_at` call sites that armed it (`timers[]` in `*.wakeups.json`, `file:line`, arms, min delay); profiler cost. Symbols come from the mapped binary's build-id in `NIX_DEBUG_INFO_DIRS`, `STILRA_DEBUG_DIRS`, `/usr/lib/debug`; without them rows name `module+offset` and the note says so. Memory rows belong to the memory section.
- Resource sampler backs off when our processes use < 5% of a core for 8 ticks: one light read/s, heavy (threads, smaps_rollup, DRM) every 10 s; full 4 Hz/1 Hz as soon as they exceed it. Budget at idle: < 0.05% CPU, < 8 MB RSS.

## Profiler cost and surface evidence
- `report.md` shows ring and sampler overhead per process (`*.wakeups.json` `profiler`), sampler µs per heavy and light tick, and the dump's loop block (`profiler.json` `loop_block_ns`; each control command also records a `control-handler` span; the dump's own cost is in its capture as a `dump-block` span).
- Per surface: **Surface uploads** (bytes, rects, staging pool hit/miss; pool hit/miss for commit staging and frame staging; staged vs pinned bytes; per-surface GPU copy ms), **Why not lazy** (gate bits per app, `state/lazy.rs::gate`, plus dwell: share of surface time lazy or held by each bit, from gate-change instants closed at capture end; `report.json` `gate_dwell_ms`), **Viewport damage** (surface damage vs mapped buffer rect; fallbacks to the whole buffer list their reason) and **Oversized surfaces** (WM-16, not drawn).
- **Commit rate and wakes**: commits/s per surface and client from `surface-commit` (every validated commit: buffer kind, fenced, subsurface/sync, held in a sync cache), loop wakes/s by token, and per client the loop wakes that carried one of its commits and commits per wake. Wakes without a commit are frame, GPU, timer or input wakes. **Wakeup sources** also show per-token handler time (total, p50/p99 log2 bucket) from in-process counters, so a 2000+ wakes/s loop costs no ring events.
- **Flows**: `trace.json` draws Perfetto flow arrows (`cat commit-flow`) per applied commit: `client-commit` → `surface-applied` → the `output-frame` that composed it, plus `superseded` arrows from a replaced cached commit to its replacement (≤4000 flows, evenly thinned). Join key is the wire-commit ns carried in `surface-applied` arg2.
- **A/B with noise**: `stilra-profile ab --baseline DIR… --candidate DIR… [--min-percent 2] [--markdown]` compares repeated captures per side (mean ± 95% CI, Welch t-test) over frame p99/miss rate per output, commits/s, wakes/s and commit-free wake share. A delta is `significant` only past the t critical value and `--min-percent`; one run per side reports "noise unknown". Exit 1 on a significant regression of a lower-is-better metric, 2 when no shared metric. Schema `schema_version: 1` (`ab.py`).
- **Fast-commit bench**: `bench-frame-profile BIN --renderer software --commit-burst SECONDS [--burst N]` (`WM_PROFILE` set) runs `wm-bench surface burst` (N back-to-back commits per frame callback, env `WM_BENCH_BURST`; add `WM_BENCH_BUFFER=udmabuf WM_BENCH_SYNCOBJ=1` for fenced dmabuf where a render node exists) beside a desync-subsurface client under the fake KMS clock and prints the **Commit rate and wakes** section.
- Journeys: a case calls `metrics.record(name=value)`; the host prints and keeps `.target/journey-metrics/latest.json`. `just journey --repeat N [--seed S] CASE` runs each job N times and reports pass counts and metric spread; workers seed `random` (default 1).

## Report fields added by PF4 (additive; `schema_version` unchanged)
- `costly_clients[]`: `gate_dwell_ms` (`lazy` and per gate bit, ms), `viewport_fallback` (reason → count), `upload.staged_bytes`, `upload.pinned_bytes`, `upload.gpu_copy_ns`.
- Trace: `dump-block` (dump cost in its own capture), `surface-viewport-fallback`, `surface-upload-path`. `samples.jsonl` now exists for plain dumps; `profiler.json` `trace_rings.occupied_bytes` is shown as used/reserved.

## Memory
- Rank host memory by total/process/mapping PSS (apportions shared pages). Growth: first vs last sample. Raw samples include RSS, mappings, SHM, swap; unnamed mappings limit attribution.
- Keep owner/cache bytes, PSS and DRM totals separate to avoid double counting. Vulkan memory-budget values are estimates. Profiler ring capacity, occupied bytes and residency differ; compare matched PSS.
- Allocation lifetime evidence joins stack allocations/frees by process generation. Optional `heaptrack.<component>.<pid>.zst` snapshots are analyzed with `heaptrack_print` when available.

### Idle-budget memory tree (PF7)
- Report section `## Idle budget: memory` (`stilra_profile/memory_tree.py`, from wm `memory.snapshot.json`): wm PSS by kernel mapping class (`/proc/self/smaps`: `[heap]`, glibc arenas, `[anon:stilra:*]`, memfd/shm, GPU/driver, thread stacks, per-library text/data) → allocator (`mallinfo2`: live vs held) → gauges → sampled heap subsystem → top 20 call sites (function, file:line, live bytes, bytes from last 60 s).
- **Unclassified** = anonymous PSS no class owns after subtracting malloc's mmapped chunks. Limit 15% of wm PSS in headless idle (journey `profile-gpu`); above it a reporter is missing: inspect `top_plain_anon`.
- Heap sampler: `stilra_sys::heap_profile::SamplingAllocator`, wm `#[global_allocator]`. Off = one relaxed load per alloc; on (whenever profiling records) = per-thread byte countdown (mean 512 KiB, `STILRA_HEAP_SAMPLE_KIB`), frame-pointer stack walk on trip, live table keyed by pointer, unbiased weights. Hooks never allocate; tables are static (resident only when touched). It sees only allocations made after it starts: for startup memory run with `STILRA_PROFILE` set; the report prints the sampled fraction of live heap.
- Symbolization is offline (`addr2line` on the module, separate debug info by build id from `STILRA_DEBUG_DIRS`/`NIX_DEBUG_INFO_DIRS`). Without debug info rows show function names only.
- Mappings we create are named with `stilra_sys::vma::name` (`PR_SET_VMA_ANON_NAME`; silent on old kernels) and memfds with `anonymous_file_named(c"stilra:<owner>")`.
- Sampler starts with wm under `STILRA_PROFILE=1` or an explicit `STILRA_HEAP_SAMPLE_KIB` (`0` disables), otherwise when a capture starts; ordinary sessions never sample. It needs frame pointers: release builds and, via `.cargo/config.toml`, dev/flow builds force them. Named regions are also kept in an in-process registry (`vma::regions`), because the kernel label is missing without `CONFIG_ANON_VMA_NAME`.
- wl_shm pool mappings split per client (`shm:client pid N <comm>`) from the pool file inode recorded at `create_pool`. Heap tags set: shm, dmabuf, icons, config; gauge: `Toplevel icons`. wm holds no font/glyph cache (those live in app processes).
- Not yet: `VK_EXT_device_memory_report` log (needs a real GPU to confirm RADV support; none in the dev VM), `stilra profile trim` and allocator install in non-wm binaries (PF6 control/profiling paths), tags for wayland/render/input.


## Improvement report
After handoff of profiler-based perf work, send lead `profiler:` (report only). Rank gaps you hit; per item: problem hit, design, value, effort S/M/L, file:line, journey/bench proof. Push for best-in-class:
- Coverage: kernel/GPU (DRM flip arm, fence timeline, sched wake/preempt, faults), per-pass GPU time, per-surface upload bytes.
- Causality: flow IDs commit→upload→compose→fence→flip→feedback, per client/surface.
- Auto diagnosis: critical path per slow frame, slip classifier, "why frame N late", anomaly flags.
- A/B diff with noise; clock domains and uncertainty; ring loss.
- Repro: owner capture → headless replay; fake-clock latency/jitter knobs; injected ground truth.
- Overhead/observer effect; smarter triggers; query CLI, Perfetto flows; documented versioned schema.

End: top 3, hardware-only items.
