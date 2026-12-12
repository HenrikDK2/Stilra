# Profile the desktop

- In session: `stilra-profile record 30s`, reproduce. Manual: `start`, `status`, `stop`; `record`/`start` accept `--perf` (stacks), `--workload NAME` (label).
- Analysis reads stored and DEFLATE ZIPs (under 4 GiB total expanded). Unpack beside the ZIP in a private directory, adding a numeric suffix if occupied.
- `record`, `stop`, dump shortcut: private (0600) `~/stilra-report-<date>-<time>.zip` = [issue report](../behavior/behavior-diagnostics.md#issue-report) + full losslessly compressed capture in `recording/`, no journal lines/pruning. Print/notify path; upload zip. Skip: `--no-zip` (dump: `STILRA_PROFILE_NO_ZIP=1`).
- Captures: `$XDG_STATE_HOME/stilra/profiles/` (default `~/.local/state/stilra/profiles/`). Check private app/window/path/symbol data before sharing.
- Read `report.md` **At a glance** first ([diagnosis](diagnosis.md)); distributions: `report.json`; coverage: `collector.evidence.json`; timeline: `trace.json` in [Perfetto](https://ui.perfetto.dev). Keep raw component traces, `frames.jsonl`, `session.json`, `capture.json`, `samples.jsonl`, optional perf data. After raw changes: `stilra-profile report DIR`.

## What the recording measures
- [Evidence contract](trace-contract.md#profiler-evidence-v1): monotonic spans/counters, overlap/loss/clock uncertainty. Missing ≠ zero. Separate CPU preparation, GPU completion, deadline causes, slip, stale content; presentation excludes hardware input/panel scanout. Count actual presentations, applied surface generations and observed commit-to-present latency.
- `STILRA_PROFILE=1`: disk recording from startup (Idle budget). Otherwise on-demand RAM ring: `STILRA_PROFILE_RING_MIB` 1–256 MiB/process (wm 128, others 16; lanes grow by 16 MiB on events). Dump without stopping; new captures clear history. F12 saves partial evidence.
- Collector samples every 2 s/boundaries: wm, registered components, same-user clients. CPU % of one core; deltas need both endpoints; peak = max sample. Voluntary switches estimate wakes; scheduler events identify waker; schedstat gives run-queue wait. Idle excludes presentation. Sum nonnegative DRM engine deltas; engines overlap, shared GPU memory double-counts.
- `stacks.md`, `stacks.evidence.json`: sampled CPU/off-CPU stacks ([contract](trace-contract.md#function-attribution)). Matching `NIX_DEBUG_INFO_DIRS` debug outputs (`lib/debug`); unsupported perf sources retain diagnostics.

## Idle budget (CPU and wakeups)
- Session recording: RAM lanes (wm 4 MiB, others 1 MiB); seal full blocks. Writer waits on condition variable for ≥1 MiB queued (wm), no timer/idle writes. Append zstd `seg-NNNNNNNN.seg` (`libzstd.so.1` via dlopen, else raw) in `$XDG_STATE_HOME/stilra/profiles/session-<boot>-<pid>/`. `profile-session-max` cap (MiB; wm 2048, others 256): prune oldest, log in `pruned.json`/report. Backlog >64 flush sizes drops/counts blocks. Startup deletes dead-pid dirs >1 day old.
- Profile key: newest ~1.3M decoded samples in `wm.trace.json`/`frames.jsonl`, all retained segments hard-linked in `session-segments/`. `stilra-profile report <dir|zip>` (`packages/wm/stilra-profile/src/session_segments/`) streams oldest first, one decoded segment in RAM. Header: span, segments read, pruned span. Idle/wakes/CPU use all segments/full span. `trace.json`/event sections add newest ~1.3M older samples; frames remain in newest dump window (note coverage). `session.recording.json`: sizes/pruning. `start` replaces recording/segments.
- Without `STILRA_PROFILE`: key records next 30 s; press again saves early, stops after save. Notifications only, no banner: `notify-send` → `stilra-notify`: `Profiling for 30 s…`, `Profile captured, saving…`, `Profile saved: <zip>` or `Profile capture failed: …`. Always log. Default `Mod+Shift+F12`: `profile toggle` (alias `profile-dump`).
- `stilra-profile trim`: wm `malloc_trim(0)` via control `trim`; prints RSS before/after/delta (`/proc/self/smaps_rollup`).
- CPU sampler (`stilra_sys_profiling::perf`, `libs/support/trace/src/profile/cpu.rs`): `perf_event_open` task-clock 199 Hz (`STILRA_PROFILE_CPU_HZ`, `STILRA_PROFILE_CPU=0` off), small ring/thread, kernel frame-pointer walk. On-CPU only, no idle timer. Needs `perf_event_paranoid` ≤2; else `*.cpu.json` status `unavailable: …`, no signal fallback. Thread refresh: 10 s poll or ring watermark.
- `wm.cpu.json`/`<component>-<pid>.cpu.json`: addresses, deduplicated stacks, executable map, thread CPU time, samples `[time_ns, tid, stack, source_token]` (≤200k rows). Handler intervals ≥100 µs assign sample wake token (`*.wakeups.json`); group remaining by thread.
- Report **Idle budget**: top functions (self/total, file:line, nearest in-repo caller), total/by wake source; wakes/s with timer arming call sites (`Timer::set`/`set_at`, `timers[]`: file:line, arms, min delay), profiler cost. Resolve mapped build-id via `NIX_DEBUG_INFO_DIRS`, `STILRA_DEBUG_DIRS`, `/usr/lib/debug`; else module+offset with note. Memory: separate section.
- Resource sampler idle mode: processes <5% core for 8 ticks → light 1 Hz, heavy (threads/RSS/DRM) every 30 s, smaps_rollup PSS split every 5th heavy tick. Above threshold restore light 4 Hz/heavy 1 Hz (`libs/support/trace/src/profile/resources/sampler.rs`: `IDLE_HEAVY_EVERY`, `ROLLUP_EVERY`). Idle budget <0.05% CPU, <8 MB RSS.

## Profiler cost and surface evidence
- Report overhead: per-process ring/sampler cost (`*.wakeups.json` profiler), heavy/light tick µs, loop blocking (`profiler.json` `loop_block_ns`). Each command: `control-handler`; own dump: `dump-block` ([span map](trace-contract.md#span-source-map)).
- **Surface uploads**: bytes/rects, commit/frame pool hits/misses, staged/pinned bytes, GPU copy ms. **Why not lazy**: app gate bits (`state/lazy.rs::gate`), surface time share lazy/held by bit, close intervals at capture end. **Viewport damage**: surface vs mapped buffer rect, full-buffer fallback reasons. **Oversized surfaces**: WM-16, not drawn.
- **Commit rate and wakes**: validated commits by surface/client, wakes by token, commits/wake, commit-free wakes (frame/GPU/timer/input), turns/frame/commit. Per-token handler total/p50/p99 from log2 counters, not ring events. Fields: [frame evidence](trace-contract.md#input-frame-and-surface-evidence), [wake sources](trace-contract.md#wakeup-sources).
- Wake names: `spanmap::data::{TOKENS, FAMILIES}` (checked by `cargo test -p stilra-profile evaluate`); unknown: `unmapped wm token N`. KMS `gpu frame fence` (`(1<<60)+2`, `render/gpu/kms.rs` → `capture.rs::watch`) watches fence timing/readback, no handler work. `gpu complete` (`1<<60`) headless-only. Old folded tokens marked in report.
- **Processes**: user/kernel CPU %, minor faults (total, /s). **Input and no-input seconds**: [diagnosis](diagnosis.md#episode-detection).
- **Flows**: Perfetto `commit-flow` client-commit → surface-applied → output-frame; superseded links old/new cached commits, ≤4000 evenly thinned; join surface-applied arg2 wire-commit ns.
- **A/B with noise**: `stilra-profile ab --baseline DIR… --candidate DIR… [--min-percent 2] [--markdown]`: mean ±95% CI, Welch t-test, per-output frame p99/miss rate, commits/wakes, commit-free share. Significant only above t-critical and min-percent; one run/side = noise unknown. Exit 1 significant lower-is-better regression, 2 no shared metric. Schema: [frame evidence](trace-contract.md#input-frame-and-surface-evidence); code: `packages/wm/stilra-profile/src/ab/`.
- **Fast-commit bench**: `just bench` / `wm-bench surface burst`, WM_PROFILE + `--renderer software` (lavapipe), back-to-back commits/callback (WM_BENCH_BURST), desync subsurface/fake KMS. Render node: WM_BENCH_BUFFER=udmabuf WM_BENCH_SYNCOBJ=1. Read Commit rate and wakes.
- **Loop-turn measurement**: `just bench-idle callback-loop`: syscalls/cycle and /turn. Separate `strace` pass excludes tracing cost from CPU/wakes.
- Journeys: tier-2 `profile-motion`, `profile-idle`, `profile-gpu` print values; thresholds in case; `journey-boot gate --full` runs them. Repeat nextest `--stress-count N` (tier 1) or loop `journey-boot case NAME` (tier 2).

## Report fields added by PF4 (additive; `schema_version` unchanged)
- `costly_clients[]`: `gate_dwell_ms` (lazy/per-bit ms), `viewport_fallback` (reason → count), `upload.staged_bytes`, `upload.pinned_bytes`, `upload.gpu_copy_ns`.
- Trace: [span map](trace-contract.md#span-source-map). Plain dumps: `samples.jsonl`; `profiler.json` `trace_rings.occupied_bytes` shown as used/reserved.

## Memory
- Rank total/process/mapping PSS (apportioned shared pages); growth = last − first sample. Raw RSS/mappings/SHM/swap; unnamed mappings limit attribution.
- Separate owner/cache bytes, PSS and DRM totals; Vulkan budget estimated. Ring capacity, occupied bytes, residency differ; compare matched PSS.
- Join allocation/free by process generation/lifetime ID. Optional `heaptrack.<component>.<pid>.zst`: `heaptrack_print` if available.

### Idle-budget memory tree (PF7)
- Report `## Idle budget: memory` (`packages/wm/stilra-profile/src/memory_tree/`, wm `memory.snapshot.json`): wm PSS by mapping (`/proc/self/smaps`: heap, glibc arenas, `[anon:stilra:*]`, memfd/shm, GPU/driver, stacks, library text/data) → allocator (`mallinfo2`: live/held) → gauges → sampled heap subsystem → top 20 sites (function, file:line, live bytes, bytes from last 60 s).
- **Unclassified** = unowned anonymous PSS minus malloc mmapped chunks; limit 15% wm PSS in headless idle (`profile-gpu`); above = missing reporter, inspect `top_plain_anon`.
- Reconcile `named:pixels` PSS with surface/DMA-BUF fallback/parked images/CPU readers/row-diff gauges; >±5% = GAP (names ungauged holder). Separate KMS dumb buffers (painted subset), HDR heap, vk-host-import readback spare (`memory_tree/pixels.rs`).
- Heap sampler: `stilra_sys_profiling::heap_profile::SamplingAllocator`, wm `#[global_allocator]`. Off: one relaxed load/alloc. On: per-thread byte countdown (mean 512 KiB, `STILRA_HEAP_SAMPLE_KIB`), frame-pointer walk on trip, live table by pointer, unbiased weights. Hooks never allocate; static tables resident on touch. Only allocations after start; report sampled live-heap fraction.
- Starts with wm if `STILRA_PROFILE=1` or explicit `STILRA_HEAP_SAMPLE_KIB` (0 disables), else on capture; ordinary sessions never sample. Needs frame pointers (release forced, dev/flow via `.cargo/config.toml`).
- Symbols: offline `addr2line` on module, debug info by build-id from `STILRA_DEBUG_DIRS`/`NIX_DEBUG_INFO_DIRS`; no debug info → function names only.
- Name mappings: `stilra_sys::vma::name` (`PR_SET_VMA_ANON_NAME`, silent on old kernels; needs `CONFIG_ANON_VMA_NAME`); keep `vma::regions`. Memfds: `anonymous_file_named(c"stilra:<owner>")`.
- wl_shm pools per client (`shm:client pid N <comm>`, `create_pool` inode). Heap tags: shm, dmabuf, icons, config; gauge: Toplevel icons. Font/glyph caches in apps, not wm.
- Gaps: `VK_EXT_device_memory_report` (RADV needs real GPU, absent in dev VM), allocator in non-wm binaries (PF6 control/profiling), wayland/render/input tags.

## Improvement report
After profiler work handoff, send lead `profiler:` (report only). Rank gaps: problem, design, value, effort S/M/L, file:line, journey/bench proof.
- Coverage: kernel/GPU (DRM flip arm, fences, sched wake/preempt, faults), per-pass GPU time, per-surface uploads.
- Causality: commit→upload→compose→fence→flip→feedback IDs by client/surface.
- Diagnosis: slow-frame critical path, slip cause, anomaly flags.
- Comparison: noisy A/B, clock uncertainty, ring loss.
- Repro: owner capture→headless replay, fake-clock latency/jitter, injected ground truth.
- Overhead: observer effect, smart triggers, query CLI, Perfetto flows, versioned schema.

End: top 3, hardware-only items.

## Work by path
- `report.json` `work_costs` groups retained observations by path and unit, with count, sum, peak and first observed peak time in monotonic ns. Missing groups are unavailable. Check producer loss and clock coverage before comparing.
- `scene-cover` records damage, occluded and background fill pixels before drawing, then next frame ID. Compare with `surface-scene` (surface, image scissor px, flags, 1 visit only/2 BLIT/3 FILL, 0 legacy unknown). Flags low two bits classify opaque format, unknown alpha, opaque solid or full opaque declaration over an unscaled, stationary sample. Higher bits mark opacity reduction, rounded outline, animation, capture exclusion, scaling, content clip, background layer, backdrop pass and filter. Areas can overlap. They exclude borders, snapshots and overlays and do not establish removable overdraw.
- `hdr-pass` records COLOR frame/native and ENCODE/ICC (1–4), px and source/destination transform codes (source bit 8 forces opaque). Counts reflect recorded rectangles, not GPU duration.
- `shm-rows` packs row bytes/stride and attempted rows/(changed+1) into high/low 32-bit halves. Zero low half means unavailable. Hash changes include unknown row slots. Compare `changed` with `compared`. Route 1–6 = hash, scatter (cached read with kernel fallback), sealed borrow, kernel, damage copy, compare. Bit 8 means read since last sweep, a warmth proxy. Arg3 = thread CPU ns+1 for attempts ≥64 KiB, else zero. Wall spans include failed attempts.
- `scale-path` records surface ID, source/destination width and height, crop x/y/w/h (16-bit lanes, high first), flags and input damage px (low 48 bits). Flags = CPU, deferred, DMA-BUF GPU, CPU reader (1–4), transform at bit 4, alpha and ten-bit flags at bits 8–9. Zero source size means unknown. Times cover host work, including damage projection. Compare actual GPU sampling with scene draws.
- `texture-request` (surface, current commit generation, current frame sequence, cause) encloses `texture-readback` (surface, bytes requested, result 1 success/2 failure/0 legacy, reserved). Causes 1–9 = eligible close, window capture, matching preview active, corners, scale, HDR, SHM fallback, replacement and renderer reset. Context is not proof of first presentation or unique capture consumer. `close-decision` records surface, generation, lazy flag, decision (hidden, ineligible, eligible, no animation). Check `snapshot-storage` for actual success.
- `capture-plan` records selection (expanded, PQ bounds, single, packing no smaller, sparse), region count and summed/bounding px. `capture-readback` records completed host payload bytes (scene, PQ), scene regions, valid flag. `mirror-plan` records planned scanout bytes, regions, PQ flag. Plans do not establish device completion.
- `surface-storage` records surface ID, main and parked image lengths, change (commit/hide/show/detach/role loss/destroy/scale/sample/restore, 1–9), mapped/lazy/scaled/DMA flags at bits 8–11 and map generation above bit 15. `reader-storage` records nonempty cache lengths, `snapshot-storage` records lengths at transfer (1) and release (0). Peaks indicate logical storage at observed transitions. Do not sum repeated observations or infer PSS, pending GPU release or leaks.
- Component traces count panel protocol event types, sketches changing urgency versus geometry/mode only, desktop sync versus skip, painted rail/popup commits, notification holds versus ignored events and notification commits. These are event counts, not avoided wakes. Compare component wake and CPU counters separately.
- Wallpaper playlist `wallpaper-decode` records compressed length/capacity, `wallpaper-place` decoded capacity, requested bytes and mode, `wallpaper-preload` accepted output/generation and current/next capacities. Reload and failed attempts can have partial coverage.
