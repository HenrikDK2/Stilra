# Profile the desktop

- In session: `stilra-profile record 30s`, reproduce. Manual: `start`, `status`, `stop`; `--perf` adds stacks.
- `record`/`start`: `--workload NAME` labels capture.
- `record`, `stop`, dump shortcut: private (0600) `~/stilra-report-<date>-<time>.zip` = [issue report](../behavior/behavior-diagnostics.md#issue-report) + full capture under `recording/`, uncompressed, no journal lines/pruning. Print/notify path; upload zip. Skip: `--no-zip` (dump: `STILRA_PROFILE_NO_ZIP=1`).
- Captures: `$XDG_STATE_HOME/stilra/profiles/` (default `~/.local/state/stilra/profiles/`). Check private app/window/path/symbol data before sharing.
- Read `report.md` **At a glance** first: ranked culprit/cause/entry points/missing evidence ([diagnosis](diagnosis.md)); defect corpus: `cargo test -p stilra-profile evaluate`. Findings: report.md; distributions: `report.json`; coverage: `collector.evidence.json`; `trace.json` in [Perfetto](https://ui.perfetto.dev). Keep raw component traces, `frames.jsonl`, `session.json`, `capture.json`, `samples.jsonl`, optional perf data. Rebuild after raw changes: `stilra-profile report DIR`.

## What the recording measures
- Linux monotonic spans/counters; stages may overlap. Observed presentation excludes hardware input/panel scanout. Missing = unknown, not zero. Separate CPU preparation, GPU completion, deadline causes, slip, stale content.
- `STILRA_PROFILE=1`: continuous disk recording from startup (Idle budget). Else on-demand RAM ring: `STILRA_PROFILE_RING_MIB` 1–256 MiB/process (wm 128, others 16; lanes grow in 16 MiB chunks on events). Dump snapshots without stopping; new captures clear history. Loss/overwrite, exhausted lanes, mismatched clocks/windows invalidate dependent comparisons. F12 saves partial evidence.
- Count actual presentations, applied surface generations, observed commit-to-present latency.
- Resource samples every 2 s/boundaries: wm, registered components, same-user clients. CPU % of one core; deltas need both endpoints; peak = highest sample.
- Voluntary context-switch delta estimates wakes; identifying waker needs scheduler events. Run-queue wait: schedstat. Idle excludes presentation. Sum nonnegative DRM engine deltas; engines can overlap, shared GPU memory double-count.
- `stacks.md` and `stacks.evidence.json` show sampled CPU/off-CPU stacks. Use matching `NIX_DEBUG_INFO_DIRS` debug outputs (`lib/debug`); unsupported perf sources retain diagnostics.

## Idle budget (CPU and wakeups)
- Session recording (`STILRA_PROFILE=1`): RAM lanes (wm 4 MiB, others 1 MiB); seal full blocks. Writer waits on condition variable for ≥1 MiB queued (wm), no timer/idle writes. Append zstd `seg-NNNNNNNN.seg` (`libzstd.so.1` via dlopen, else raw) in `$XDG_STATE_HOME/stilra/profiles/session-<boot>-<pid>/`. `profile-session-max` cap (MiB, wm default 2048, others 256): prune oldest, record in `pruned.json`/report session line. Backlog >64 flush sizes drops/counts blocks. Startup deletes dead-pid dirs older than a day.
- Profile key saves all retained data: `wm.trace.json`/`frames.jsonl` newest ~1.3M decoded samples; all segments hard-linked in `session-segments/`, zip uncompressed. `stilra-profile report <dir|zip>` (`packages/wm/stilra-profile/src/session_segments/`) streams oldest first, one decoded segment in RAM. Header: session span, segments read, pruned span. Divide idle budget/wakes/CPU by full span; count all segments. `trace.json`/event sections add newest ~1.3M older samples only; frames stay in newest dump window, note in coverage. `session.recording.json`: sizes/prune state. `start` replaces recording, drops segments.
- Without `STILRA_PROFILE`, key records next 30 s; press again saves early, stops after save. Notifications only (no banner), `notify-send` → `stilra-notify`: `Profiling for 30 s…`, `Profile captured, saving…`, `Profile saved: <zip>` or `Profile capture failed: …`. Log all even without notify-send. Default `Mod+Shift+F12`: `profile toggle` (alias `profile-dump`).
- `stilra-profile trim`: control `trim` runs wm `malloc_trim(0)`, prints RSS before/after/delta (`/proc/self/smaps_rollup`).
- CPU sampler (`stilra_sys_profiling::perf`, `libs/support/trace/src/profile/cpu.rs`): `perf_event_open` task-clock 199 Hz (`STILRA_PROFILE_CPU_HZ`, `STILRA_PROFILE_CPU=0` off), small ring/thread, kernel frame-pointer walk. On-CPU only, no idle timer. Requires `perf_event_paranoid` ≤2; else `*.cpu.json` `status` = `unavailable: …`, no signal fallback yet. New threads at next refresh (10 s poll or ring watermark).
- `wm.cpu.json` / `<component>-<pid>.cpu.json`: raw addresses, deduplicated stacks, executable map, per-thread CPU time, samples `[time_ns, tid, stack, source_token]` (≤200k rows). Keep handlers ≥100 µs as intervals; samples inside carry wakeup source token (name in `*.wakeups.json`); group others by thread.
- `report.md` **Idle budget**: top functions (self/total, `file:line`, nearest in-repo caller), overall/by wakeup source; wakes/s by source with arming `Timer::set`/`set_at` call sites (`timers[]` in `*.wakeups.json`, `file:line`, arms, min delay); profiler cost. Symbols by mapped binary build-id in `NIX_DEBUG_INFO_DIRS`, `STILRA_DEBUG_DIRS`, `/usr/lib/debug`; else `module+offset` with note. Memory rows in memory section.
- Resource sampler slows when our processes use < 5% of a core for 8 ticks: one light read/s, heavy (threads, RSS, DRM) every 30 s (`libs/support/trace/src/profile/resources/sampler.rs` `IDLE_HEAVY_EVERY`), smaps_rollup PSS split on every 5th heavy tick (`ROLLUP_EVERY`); restore 4 Hz light / 1 Hz heavy once exceeded. Budget at idle: < 0.05% CPU, < 8 MB RSS.

## Profiler cost and surface evidence
- `report.md`: ring/sampler cost per process (`*.wakeups.json` `profiler`), sampler µs per heavy/light tick, dump loop block (`profiler.json` `loop_block_ns`; each control command records `control-handler`; own dump cost is `dump-block` in its capture).
- Per surface: **Surface uploads** (bytes, rects, pool hit/miss for commit/frame staging; staged vs pinned bytes; per-surface GPU copy ms), **Why not lazy** (gate bits per app, `state/lazy.rs::gate`, dwell: surface time share lazy/held by each bit, gate-change instants closed at capture end; `report.json` `gate_dwell_ms`), **Viewport damage** (surface damage vs mapped buffer rect; whole-buffer fallback reasons) and **Oversized surfaces** (WM-16, not drawn).
- **Commit rate and wakes**: validated `surface-commit` rates by surface/client, wakes by token, per-client commits/wake, commit-free wakes (frame/GPU/timer/input), loop turns per frame/commit. Per-token handler time total/p50/p99 from log2 counters, not per-wake ring events. Fields: [trace contract](trace-contract.md#input-frame-and-surface-evidence).
- Wake names: `spanmap::data::{TOKENS, FAMILIES}` (`cargo test -p stilra-profile evaluate` checks constants); unknown prints `unmapped wm token N`. KMS `gpu frame fence` (`(1<<60)+2`, `render/gpu/kms.rs` → `capture.rs::watch`) watches render fence for timing/readback; no handler work. `gpu complete` (`1<<60`) is headless-only. Old captures folded frame-fence/staging-idle wakes into gpu complete; report marks folds.
- **Processes**: per-process user/kernel CPU %, minor faults (total, /s). **Input and no-input seconds**: [diagnosis](diagnosis.md#episode-detection).
- **Idle budget: memory**: reconcile `named:pixels` PSS with surface/DMA-BUF fallback/parked images/CPU readers/row-diff gauges; >±5% = GAP (names ungauged holder). Separate KMS dumb buffers (painted subset), HDR heap and vk-host-import readback spare. See `stilra-profile/src/memory_tree/pixels.rs`.
- **Flows**: Perfetto `commit-flow` arrows client-commit → surface-applied → output-frame; superseded links old/new cached commits, ≤4000 evenly thinned; join on surface-applied arg2 wire-commit ns.
- **A/B with noise**: `stilra-profile ab --baseline DIR… --candidate DIR… [--min-percent 2] [--markdown]`: mean ±95% CI, Welch t-test, per-output frame p99/miss rate, commits/wakes and commit-free share. Significant only above t-critical and min-percent; one run/side = noise unknown. Exit 1 for significant lower-is-better regression, 2 no shared metric; schema_version 1 (`packages/wm/stilra-profile/src/ab/`).
- **Fast-commit bench**: `just bench` / `wm-bench surface burst`, WM_PROFILE + `--renderer software` (lavapipe), back-to-back commits per callback (WM_BENCH_BURST), desync subsurface/fake KMS. With render node: WM_BENCH_BUFFER=udmabuf WM_BENCH_SYNCOBJ=1. Read Commit rate and wakes.
- **Loop-turn measurement**: `just bench-idle callback-loop` reports syscalls/cycle and /turn. Separate `strace` pass excludes tracing cost from CPU/wake metrics.
- Journeys: tier-2 perf cases (`profile-motion`, `profile-idle`, `profile-gpu`) print values, keep thresholds in case; `journey-boot gate --full` runs them. Repeat nextest `--stress-count N` (tier 1) or loop `journey-boot case NAME` (tier 2).

## Report fields added by PF4 (additive; `schema_version` unchanged)
- `costly_clients[]`: `gate_dwell_ms` (`lazy` and per gate bit, ms), `viewport_fallback` (reason → count), `upload.staged_bytes`, `upload.pinned_bytes`, `upload.gpu_copy_ns`.
- Trace: `dump-block` (dump cost in its own capture), `surface-viewport-fallback`, `surface-upload-path`. Plain dumps have `samples.jsonl`; `profiler.json` `trace_rings.occupied_bytes` is shown as used/reserved.

## Memory
- Rank total/process/mapping PSS (shared pages apportioned). Growth = first vs last sample. Raw RSS/mappings/SHM/swap; unnamed mappings limit attribution.
- Separate owner/cache bytes, PSS, DRM totals to avoid double counting. Vulkan memory-budget values are estimates. Profiler ring capacity, occupied bytes, residency differ; compare matched PSS.
- Allocation lifetime evidence joins stack allocations/frees by process generation. Analyze optional `heaptrack.<component>.<pid>.zst` via `heaptrack_print` if available.

### Idle-budget memory tree (PF7)
- Report section `## Idle budget: memory` (`packages/wm/stilra-profile/src/memory_tree/`, from wm `memory.snapshot.json`): wm PSS by kernel mapping class (`/proc/self/smaps`: `[heap]`, glibc arenas, `[anon:stilra:*]`, memfd/shm, GPU/driver, thread stacks, per-library text/data) → allocator (`mallinfo2`: live vs held) → gauges → sampled heap subsystem → top 20 call sites (function, file:line, live bytes, bytes from last 60 s).
- **Unclassified** = unowned anonymous PSS after subtracting malloc mmapped chunks. Limit 15% of wm PSS in headless idle (journey `profile-gpu`); above: missing reporter; inspect `top_plain_anon`.
- Heap sampler: `stilra_sys_profiling::heap_profile::SamplingAllocator`, wm `#[global_allocator]`. Off = one relaxed load per alloc; on (whenever profiling records) = per-thread byte countdown (mean 512 KiB, `STILRA_HEAP_SAMPLE_KIB`), frame-pointer stack walk on trip, live table keyed by pointer, unbiased weights. Hooks never allocate; static tables resident only when touched. Samples only allocations after start; for startup memory set `STILRA_PROFILE`. Report sampled fraction of live heap.
- Resolve symbols offline (`addr2line` on the module, separate debug info by build id from `STILRA_DEBUG_DIRS`/`NIX_DEBUG_INFO_DIRS`). Without debug info, function names only.
- Name own mappings with `stilra_sys::vma::name` (`PR_SET_VMA_ANON_NAME`; silent on old kernels) and memfds with `anonymous_file_named(c"stilra:<owner>")`.
- Sampler starts with wm under `STILRA_PROFILE=1` or an explicit `STILRA_HEAP_SAMPLE_KIB` (`0` disables), otherwise when a capture starts; ordinary sessions never sample. Needs frame pointers: forced in release; dev/flow via `.cargo/config.toml`. Keep named regions in in-process `vma::regions` too; kernel label needs `CONFIG_ANON_VMA_NAME`.
- wl_shm pool mappings split per client (`shm:client pid N <comm>`) using pool inode from `create_pool`. Heap tags set: shm, dmabuf, icons, config; gauge: `Toplevel icons`. Font/glyph caches live in apps, not wm.
- Not yet: `VK_EXT_device_memory_report` log (needs real GPU to confirm RADV support; none in dev VM), allocator install in non-wm binaries (PF6 control/profiling paths), tags for wayland/render/input.


## Improvement report
After profiler work handoff, send lead `profiler:` (report only). Rank gaps: problem, design, value, effort S/M/L, file:line, journey/bench proof. Aim best-in-class:
- Coverage: kernel/GPU (DRM flip arm, fence timeline, sched wake/preempt, faults), per-pass GPU time, per-surface upload bytes.
- Causality: flow IDs commit→upload→compose→fence→flip→feedback, per client/surface.
- Auto diagnosis: critical path per slow frame, slip classifier, "why frame N late", anomaly flags.
- A/B diff with noise; clock domains and uncertainty; ring loss.
- Repro: owner capture → headless replay; fake-clock latency/jitter knobs; injected ground truth.
- Overhead/observer effect; smarter triggers; query CLI, Perfetto flows; documented versioned schema.

End: top 3, hardware-only items.
