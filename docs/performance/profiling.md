# Profile the desktop

- In session, `stilra-profile record 30s` and reproduce. Manual: `start`, `status`, `stop`; `--perf` adds stacks.
- `record`/`start`: `--workload NAME` labels capture.
- `record`, `stop`, dump shortcut: private (0600) `~/stilra-report-<date>-<time>.zip` = [issue report](../behavior/behavior-diagnostics.md#issue-report) + full capture under `recording/`, uncompressed, no journal lines/pruning. Print/notify path; upload zip. Skip: `--no-zip` (dump: `STILRA_PROFILE_NO_ZIP=1`).
- Captures live under `$XDG_STATE_HOME/stilra/profiles/` (default `~/.local/state/stilra/profiles/`). Review private app, window, path and symbol data before sharing.
- Start `report.md` **At a glance**: ranked culprit/cause/entry points/missing evidence ([diagnosis](diagnosis.md)); defect corpus: `cargo test -p stilra-profile evaluate`. Findings in report.md, distributions in `report.json`, coverage in `collector.evidence.json`; `trace.json` in [Perfetto](https://ui.perfetto.dev). Keep raw component traces, `frames.jsonl`, `session.json`, `capture.json`, `samples.jsonl`, optional perf data. Rebuild after raw changes: `stilra-profile report DIR`.

## What the recording measures
- Linux monotonic spans/counters; stages may overlap. Observed presentation excludes hardware input/panel scanout. Missing = unknown, not zero. Separate CPU preparation, GPU completion, deadline causes, slip, stale content.
- `STILRA_PROFILE=1`: continuous disk recording from startup (Idle budget). Else on-demand RAM ring: `STILRA_PROFILE_RING_MIB` 1–256 MiB/process (wm 128, others 16; lanes grow in 16 MiB chunks on events). Dump snapshots without stopping; new captures clear history. Loss/overwrite, exhausted lanes, mismatched clocks/windows invalidate dependent comparisons. F12 saves partial evidence.
- Count actual presentations, applied surface generations and observed commit-to-present latencies.
- Resource samples every 2 s/boundaries: wm, registered components, same-user clients. CPU % of one core; deltas need both endpoints; peak = highest sample.
- Voluntary context-switch delta proxies wakes; waker attribution needs scheduler events. Run-queue wait: schedstat. Idle excludes presentation. Sum nonnegative DRM engine deltas; engines can overlap, shared GPU memory double-count.
- `stacks.md` and `stacks.evidence.json` report sampled CPU/off-CPU stacks. Use matching `NIX_DEBUG_INFO_DIRS` debug outputs (`lib/debug`); unsupported perf sources retain diagnostics.

## Idle budget (CPU and wakeups)
- Session recording (`STILRA_PROFILE=1`): RAM lanes (wm 4 MiB, others 1 MiB); full lane seals block. Writer waits on condition variable for ≥1 MiB queued (wm), no timer/idle writes. Append zstd `seg-NNNNNNNN.seg` (`libzstd.so.1` via dlopen, else raw) in `$XDG_STATE_HOME/stilra/profiles/session-<boot>-<pid>/`. Cap `profile-session-max` (MiB, wm default 2048, others 256): prune oldest, record in `pruned.json`/report session line. Backlog >64 flush sizes drops/counts blocks. Startup deletes dead-pid dirs older than a day.
- Profile key saves all retained recording: `wm.trace.json`/`frames.jsonl` newest ~1.3M decoded samples; all segments hard-linked in `session-segments/`, zip uncompressed. `stilra-profile report <dir|zip>` (`packages/wm/stilra-profile/src/session_segments/`) streams oldest first, one decoded segment in memory. Header: session span, segments read, pruned span. Idle budget/wakes/CPU divide by full span; counts cover all segments. `trace.json`/event sections add newest ~1.3M older samples only; frames stay newest dump window, labelled in coverage. `session.recording.json`: sizes/prune state. `start` replaces recording, discards segments.
- Without `STILRA_PROFILE`, key records next 30 s; press again saves early, stops after save. Notifications only (no banner), `notify-send` → `stilra-notify`: `Profiling for 30 s…`, `Profile captured, saving…`, `Profile saved: <zip>` or `Profile capture failed: …`. All logged even if notify-send unavailable. Default `Mod+Shift+F12`: `profile toggle` (alias `profile-dump`).
- `stilra-profile trim`: control `trim` runs `malloc_trim(0)` in wm, prints RSS before/after/delta (`/proc/self/smaps_rollup`).
- CPU sampler (`stilra_sys_profiling::perf`, `libs/support/trace/src/profile/cpu.rs`): `perf_event_open` task-clock 199 Hz (`STILRA_PROFILE_CPU_HZ`, `STILRA_PROFILE_CPU=0` off), small ring/thread, kernel frame-pointer walk. Only on-CPU samples, no idle timer. Needs `perf_event_paranoid` ≤2; else `*.cpu.json` `status` = `unavailable: …`, no signal fallback yet. New threads at next refresh (10 s poll or ring watermark).
- `wm.cpu.json` / `<component>-<pid>.cpu.json`: raw addresses, deduplicated stacks, executable map, per-thread CPU time, samples `[time_ns, tid, stack, source_token]` (≤200k rows). Handlers of ≥100 µs are kept as intervals, so a sample inside one carries the wakeup source token (name in `*.wakeups.json`); other samples are grouped by thread.
- `report.md` **Idle budget**: top functions (self/total, `file:line`, nearest in-repo caller) overall and per wakeup source; wakeups/s by source with the `Timer::set`/`set_at` call sites that armed it (`timers[]` in `*.wakeups.json`, `file:line`, arms, min delay); profiler cost. Symbols come from the mapped binary's build-id in `NIX_DEBUG_INFO_DIRS`, `STILRA_DEBUG_DIRS`, `/usr/lib/debug`; without them rows name `module+offset` and the note says so. Memory rows belong to the memory section.
- Resource sampler backs off when our processes use < 5% of a core for 8 ticks: one light read/s, heavy (threads, RSS, DRM) every 30 s (`libs/support/trace/src/profile/resources/sampler.rs` `IDLE_HEAVY_EVERY`), smaps_rollup PSS split on every 5th heavy tick (`ROLLUP_EVERY`); full 4 Hz light / 1 Hz heavy as soon as they exceed it. Budget at idle: < 0.05% CPU, < 8 MB RSS.

## Profiler cost and surface evidence
- `report.md` shows ring and sampler overhead per process (`*.wakeups.json` `profiler`), sampler µs per heavy and light tick, and the dump's loop block (`profiler.json` `loop_block_ns`; each control command also records a `control-handler` span; the dump's own cost is in its capture as a `dump-block` span).
- Per surface: **Surface uploads** (bytes, rects, staging pool hit/miss; pool hit/miss for commit staging and frame staging; staged vs pinned bytes; per-surface GPU copy ms), **Why not lazy** (gate bits per app, `state/lazy.rs::gate`, plus dwell: share of surface time lazy or held by each bit, from gate-change instants closed at capture end; `report.json` `gate_dwell_ms`), **Viewport damage** (surface damage vs mapped buffer rect; fallbacks to the whole buffer list their reason) and **Oversized surfaces** (WM-16, not drawn).
- **Commit rate and wakes**: validated `surface-commit` rates by surface/client, wakes by token, per-client commits/wake, commit-free wakes (frame/GPU/timer/input), loop turns per frame/commit. Per-token handler time total/p50/p99 from log2 counters, not per-wake ring events. Fields: [trace contract](trace-contract.md#input-frame-and-surface-evidence).
- Wake names: `spanmap::data::{TOKENS, FAMILIES}` (`cargo test -p stilra-profile evaluate` checks constants); unknown prints `unmapped wm token N`. KMS `gpu frame fence` (`(1<<60)+2`, `render/gpu/kms.rs` → `capture.rs::watch`) watches the render fence for timing/readback; handler does no work. `gpu complete` (`1<<60`) is headless-only. Older captures folded frame-fence and staging-idle wakes into gpu complete; report marks folds.
- **Processes** lines split CPU into user and kernel % and give minor faults (total and /s) per process; the **Input and no-input seconds** section is described in [diagnosis](diagnosis.md#episode-detection).
- **Idle budget: memory**: reconcile `named:pixels` PSS with surface/DMA-BUF fallback/parked images/CPU readers/row-diff gauges; >±5% = GAP (names ungauged holder). Separate KMS dumb buffers (painted subset), HDR heap and vk-host-import readback spare. See `stilra-profile/src/memory_tree/pixels.rs`.
- **Flows**: Perfetto `commit-flow` arrows client-commit → surface-applied → output-frame; superseded links old/new cached commits, ≤4000 evenly thinned; join on surface-applied arg2 wire-commit ns.
- **A/B with noise**: `stilra-profile ab --baseline DIR… --candidate DIR… [--min-percent 2] [--markdown]`: mean ±95% CI, Welch t-test, per-output frame p99/miss rate, commits/wakes and commit-free share. Significant only above t-critical and min-percent; one run/side = noise unknown. Exit 1 for significant lower-is-better regression, 2 no shared metric; schema_version 1 (`packages/wm/stilra-profile/src/ab/`).
- **Fast-commit bench**: `just bench` / `wm-bench surface burst`, WM_PROFILE + `--renderer software` (lavapipe), back-to-back commits per callback (WM_BENCH_BURST), desync subsurface/fake KMS. With render node: WM_BENCH_BUFFER=udmabuf WM_BENCH_SYNCOBJ=1. Read Commit rate and wakes.
- **Loop-turn measurement**: `just bench-idle callback-loop` reports syscalls per cycle and per turn. Its separate `strace` pass keeps tracing overhead out of the CPU and wake measurements.
- Journeys: tier-2 perf cases (`profile-motion`, `profile-idle`, `profile-gpu`) print their measured values and keep thresholds in the case; `journey-boot gate --full` runs them. Repeat with nextest `--stress-count N` (tier 1) or `journey-boot case NAME` in a loop (tier 2).

## Report fields added by PF4 (additive; `schema_version` unchanged)
- `costly_clients[]`: `gate_dwell_ms` (`lazy` and per gate bit, ms), `viewport_fallback` (reason → count), `upload.staged_bytes`, `upload.pinned_bytes`, `upload.gpu_copy_ns`.
- Trace: `dump-block` (dump cost in its own capture), `surface-viewport-fallback`, `surface-upload-path`. `samples.jsonl` now exists for plain dumps; `profiler.json` `trace_rings.occupied_bytes` is shown as used/reserved.

## Memory
- Rank total/process/mapping PSS (shared pages apportioned). Growth = first vs last sample. Raw RSS/mappings/SHM/swap; unnamed mappings limit attribution.
- Keep owner/cache bytes, PSS and DRM totals separate to avoid double counting. Vulkan memory-budget values are estimates. Profiler ring capacity, occupied bytes and residency differ; compare matched PSS.
- Allocation lifetime evidence joins stack allocations/frees by process generation. Optional `heaptrack.<component>.<pid>.zst` snapshots are analyzed with `heaptrack_print` when available.

### Idle-budget memory tree (PF7)
- Report section `## Idle budget: memory` (`packages/wm/stilra-profile/src/memory_tree/`, from wm `memory.snapshot.json`): wm PSS by kernel mapping class (`/proc/self/smaps`: `[heap]`, glibc arenas, `[anon:stilra:*]`, memfd/shm, GPU/driver, thread stacks, per-library text/data) → allocator (`mallinfo2`: live vs held) → gauges → sampled heap subsystem → top 20 call sites (function, file:line, live bytes, bytes from last 60 s).
- **Unclassified** = anonymous PSS no class owns after subtracting malloc's mmapped chunks. Limit 15% of wm PSS in headless idle (journey `profile-gpu`); above it a reporter is missing: inspect `top_plain_anon`.
- Heap sampler: `stilra_sys_profiling::heap_profile::SamplingAllocator`, wm `#[global_allocator]`. Off = one relaxed load per alloc; on (whenever profiling records) = per-thread byte countdown (mean 512 KiB, `STILRA_HEAP_SAMPLE_KIB`), frame-pointer stack walk on trip, live table keyed by pointer, unbiased weights. Hooks never allocate; tables are static (resident only when touched). It sees only allocations made after it starts: for startup memory run with `STILRA_PROFILE` set; the report prints the sampled fraction of live heap.
- Symbolization is offline (`addr2line` on the module, separate debug info by build id from `STILRA_DEBUG_DIRS`/`NIX_DEBUG_INFO_DIRS`). Without debug info rows show function names only.
- Mappings we create are named with `stilra_sys::vma::name` (`PR_SET_VMA_ANON_NAME`; silent on old kernels) and memfds with `anonymous_file_named(c"stilra:<owner>")`.
- Sampler starts with wm under `STILRA_PROFILE=1` or an explicit `STILRA_HEAP_SAMPLE_KIB` (`0` disables), otherwise when a capture starts; ordinary sessions never sample. It needs frame pointers: release builds and, via `.cargo/config.toml`, dev/flow builds force them. Named regions are also kept in an in-process registry (`vma::regions`), because the kernel label is missing without `CONFIG_ANON_VMA_NAME`.
- wl_shm pool mappings split per client (`shm:client pid N <comm>`) from the pool file inode recorded at `create_pool`. Heap tags set: shm, dmabuf, icons, config; gauge: `Toplevel icons`. wm holds no font/glyph cache (those live in app processes).
- Not yet: `VK_EXT_device_memory_report` log (needs a real GPU to confirm RADV support; none in the dev VM), allocator install in non-wm binaries (PF6 control/profiling paths), tags for wayland/render/input.


## Improvement report
After profiler work handoff, send lead `profiler:` (report only). Rank gaps: problem, design, value, effort S/M/L, file:line, journey/bench proof. Aim best-in-class:
- Coverage: kernel/GPU (DRM flip arm, fence timeline, sched wake/preempt, faults), per-pass GPU time, per-surface upload bytes.
- Causality: flow IDs commit→upload→compose→fence→flip→feedback, per client/surface.
- Auto diagnosis: critical path per slow frame, slip classifier, "why frame N late", anomaly flags.
- A/B diff with noise; clock domains and uncertainty; ring loss.
- Repro: owner capture → headless replay; fake-clock latency/jitter knobs; injected ground truth.
- Overhead/observer effect; smarter triggers; query CLI, Perfetto flows; documented versioned schema.

End: top 3, hardware-only items.
