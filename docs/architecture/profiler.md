# Profiler

`stilra-profile` records desktop activity and produces [diagnosis](profiler-diagnosis.md), [trace evidence](trace-contract.md) and [work counters](trace-work.md).

## Interface

| Command | Result |
| --- | --- |
| `stilra-profile record 30s` | Timed capture |
| `stilra-profile start`, `status`, `stop` | Manual capture control/status |
| `stilra-profile report DIR_OR_ZIP` | Rebuilt reports and merged trace from raw artifacts |
| `stilra-profile ab --baseline DIR… --candidate DIR… [--min-percent 2] [--markdown]` | Repeated-capture comparison |
| `stilra-profile trim` | WM `malloc_trim(0)`; RSS before/after/delta from `/proc/self/smaps_rollup` |

`record`/`start`: `--perf` enables stacks; `--workload NAME` labels the capture. `record`/`stop`: `--no-zip` suppresses ZIP creation.

## Artifacts

Captures: `$XDG_STATE_HOME/stilra/profiles/` (default `~/.local/state/stilra/profiles/`). `record`, `stop` and the dump shortcut save a private (0600) `~/stilra-report-<date>-<time>.zip`: [issue report](../behavior/behavior-diagnostics.md#issue-report) plus the full losslessly compressed capture in `recording/`, without journal lines/pruning. The path is printed/notified. Dump ZIP suppression: `STILRA_PROFILE_NO_ZIP=1`. Captures contain app/window/path/symbol data.

| Artifact | Contents |
| --- | --- |
| `report.md` | **At a glance**, **Episodes**, missing evidence and resource summaries |
| `report.json` | Distributions and structured findings |
| `collector.evidence.json` | Evidence coverage |
| `trace.json` | Timeline viewable in [Perfetto](https://ui.perfetto.dev) |
| Component traces, `frames.jsonl`, `session.json`, `capture.json`, `samples.jsonl`, optional perf data | Raw evidence used by `report` |

Stored/DEFLATE ZIPs must expand to under 4 GiB. Analysis unpacks beside the ZIP in a private directory, adding a numeric suffix if occupied.

## Comparison

A/B reports mean ±95% CI for per-output frame p99/miss rate, commits/wakes and commit-free share. Significance requires Welch's two-sided 5% t-critical and `--min-percent` (default 2); one run/side leaves noise unknown. Zero-variance repeats use the percent test. Exit 1: significant lower-is-better regression; 2: invalid/no shared metric. [Schema](trace-contract.md#input-frame-and-surface-evidence); [implementation](../../packages/wm/stilra-profile/src/ab/mod.rs).

## Recording

- `STILRA_PROFILE=1`: disk recording from startup. Otherwise on-demand RAM ring: `STILRA_PROFILE_RING_MIB` 1–256 MiB/process (wm 128, others 16; lanes grow by 16 MiB on events). Dump leaves recording active; new captures clear history. The profile shortcut saves the retained evidence.
- Session recording uses RAM lanes (wm 4 MiB, others 1 MiB) and sealed full blocks. The writer waits for ≥1 MiB queued (wm), without timer/idle writes. Segments: zstd `seg-NNNNNNNN.seg` (`libzstd.so.1` via dlopen, else raw), under `$XDG_STATE_HOME/stilra/profiles/session-<boot>-<pid>/`.
- `profile-session-max` caps disk MiB (wm 2048, others 256). Oldest segments are pruned and recorded in `pruned.json`/report. Backlog >64 flush sizes drops/counts blocks. Startup deletes dead-pid directories >1 day old.
- The profile key exports newest ~1.3M decoded samples to `wm.trace.json`/`frames.jsonl` and hard-links retained segments in `session-segments/`. Reports stream oldest first, one decoded segment in RAM. Idle/wakes/CPU cover all retained segments; `trace.json`/event sections add newest ~1.3M older samples. Frames cover only the newest dump window. `session.recording.json` contains sizes/pruning; the report header contains span/segments/pruned span. `start` replaces recording/segments.
- Default `Mod+Shift+F12`: `profile toggle` (alias `profile-dump`). Without `STILRA_PROFILE`, it records 30 s; a second press saves early, then stops. Notifications/logs only, no banner: `notify-send` → `stilra-notify`, with `Profiling for 30 s…`, `Profile captured, saving…`, `Profile saved: <zip>` or `Profile capture failed: …`.

## CPU and wakeups

- Collector samples every 2 s/boundaries: wm, registered components, same-user clients. CPU is % of one core; deltas require both endpoints; peak = max sample. Voluntary switches estimate wakes; scheduler events identify waker; schedstat gives run-queue wait. Idle excludes presentation. DRM usage sums nonnegative engine deltas; engines overlap and shared GPU memory double-counts.
- [Span-labelled CPU](profiler-diagnosis.md#time-attribution) is elapsed self-time and can include blocking/descheduling. Presentation timestamps exclude hardware input/panel scanout. [Evidence v1](trace-contract.md#profiler-evidence-v1) records loss, clock uncertainty, actual presentations, applied surface generations and observed commit-to-present latency.
- `stacks.md`/`stacks.evidence.json`: sampled CPU/off-CPU stacks ([contract](trace-contract.md#function-attribution)). Debug outputs come from `NIX_DEBUG_INFO_DIRS` (`lib/debug`); unsupported perf sources retain diagnostics.
- [In-process CPU sampler](../../libs/support/trace/src/profile/cpu.rs): task-clock 199 Hz (`STILRA_PROFILE_CPU_HZ`, 10–1000; `STILRA_PROFILE_CPU=0` off), per-thread rings/frame-pointer walks. Perf permission needs `perf_event_paranoid` ≤2 or `CAP_PERFMON`; `EACCES`/`EPERM`/`ENOSYS` fall back to per-thread `CLOCK_THREAD_CPUTIME_ID`/`SIGPROF`. `STILRA_PROFILE_SAMPLER=timer` forces fallback; `perf` forbids it. Status names mode/reason or `unavailable: …`. Only CPU-active threads produce samples; thread refresh uses a 10 s poll or ring watermark.
- `wm.cpu.json`/`<component>-<pid>.cpu.json`: addresses, deduplicated stacks, executable map, thread CPU time, samples `[time_ns, tid, stack, source_token]` (≤200k rows). Handler intervals ≥100 µs assign sample wake token (`*.wakeups.json`); remaining samples are grouped by thread.
- **Idle budget** report: top functions (self/total, file:line, nearest in-repo caller), total/by wake source; wakes/s with timer arming sites (`Timer::set`/`set_at`, `timers[]`: file:line, arms, min delay), profiler cost. Build-id resolution uses `NIX_DEBUG_INFO_DIRS`, `STILRA_DEBUG_DIRS`, `/usr/lib/debug`; fallback: module+offset.
- Resource sampler idle mode: processes <5% core for 8 ticks → light 1 Hz, heavy (threads/RSS/DRM) every 30 s, smaps_rollup PSS split every 5th heavy tick. Above threshold: light 4 Hz/heavy 1 Hz (`IDLE_HEAVY_EVERY`, `ROLLUP_EVERY`). Headless idle sampler limits: <0.05% CPU, <8 MB RSS.

## Report fields

- Overhead: per-process ring/sampler cost (`*.wakeups.json` profiler), heavy/light tick µs, loop blocking (`profiler.json` `loop_block_ns`). Commands emit `control-handler`; own dumps emit `dump-block` ([span map](trace-contract.md#span-source-map)).
- Surface uploads: bytes/rects, commit/frame pool hits/misses, staged/pinned bytes, GPU copy ms. Lazy state: app gate bits (`state/lazy.rs::gate`), surface time share lazy/held by bit, intervals ending at capture end. Viewport damage: surface vs mapped buffer rect, full-buffer fallback reasons. Oversized surfaces: WM-16, not drawn.
- Commit rate/wakes: validated commits by surface/client, wakes by token, commits/wake, commit-free wakes (frame/GPU/timer/input), turns/frame/commit. Per-token handler total/p50/p99 comes from log2 counters, not ring events. [Frame fields](trace-contract.md#input-frame-and-surface-evidence), [wake fields](trace-contract.md#wakeup-sources).
- Wake names: `spanmap::data::{TOKENS, FAMILIES}`; unknown: `unmapped wm token N`. KMS `gpu frame fence` (`(1<<60)+2`, `render/gpu/kms.rs` → `capture.rs::watch`) watches fence timing/readback without handler work. `gpu complete` (`1<<60`) is headless-only. Old folded tokens are marked.
- Processes: user/kernel CPU %, minor faults (total, /s); [input/no-input seconds](profiler-diagnosis.md#episode-detection).
- Perfetto `commit-flow`: client-commit → surface-applied → output-frame; superseded links old/new cached commits, ≤4000 evenly thinned; join key: surface-applied arg2 wire-commit ns.
- `costly_clients[]`: `gate_dwell_ms` (lazy/per-bit ms), `viewport_fallback` (reason → count), `upload.staged_bytes`, `upload.pinned_bytes`, `upload.gpu_copy_ns`; additive fields, unchanged `schema_version`.
- Plain dumps: `samples.jsonl`; `profiler.json` `trace_rings.occupied_bytes` appears as used/reserved.

## Memory

PSS apportions shared pages by total/process/mapping; growth = last − first sample. Raw RSS/mappings/SHM/swap remain available; unnamed mappings limit attribution. Owner/cache bytes, PSS and DRM totals are separate; Vulkan budget is estimated. Ring capacity, occupied bytes and residency differ. Allocation/free joins use process generation/lifetime ID. Optional `heaptrack.<component>.<pid>.zst` is readable by `heaptrack_print`.

Lavapipe textures occupy WM host heap/PSS. The [idle benchmark](../../tools/bench/src/idle_roundtrip.rs) keeps measured `pss_growth` and separately derives `pss_growth_ex_texture` by subtracting texture growth; software and physical-GPU PSS are different memory models.

- **Idle budget: memory** (`memory_tree`, wm `memory.snapshot.json`): `/proc/self/smaps` PSS (heap, glibc arenas, `[anon:stilra:*]`, memfd/shm, GPU/driver, stacks, library text/data) → `mallinfo2` live/held → gauges → sampled heap subsystem → top 20 sites (function, file:line, live bytes, bytes from last 60 s).
- **Unclassified** = unowned anonymous PSS minus malloc mmapped chunks. Headless idle (`profile-gpu`) limit: 15% wm PSS; `top_plain_anon` exposes missing ownership.
- `named:pixels` PSS reconciles surface/DMA-BUF fallback/parked images/CPU readers/row-diff gauges. >±5% = GAP, naming an ungauged holder. KMS dumb buffers (painted subset), HDR heap and vk-host-import readback spare remain separate (`memory_tree/pixels.rs`).
- Heap sampler: `stilra_sys_profiling::heap_profile::SamplingAllocator`, wm `#[global_allocator]`. Off: one relaxed load/alloc. On: per-thread byte countdown (mean 512 KiB, `STILRA_HEAP_SAMPLE_KIB`), frame-pointer walk, live table by pointer, unbiased weights. Allocation hooks never allocate; static tables become resident on touch. Only post-start allocations are covered; report includes sampled live-heap fraction.
- Sampling starts with wm when `STILRA_PROFILE=1` or explicit `STILRA_HEAP_SAMPLE_KIB` (0 disables), otherwise on capture. Ordinary sessions do not sample. Frame pointers: forced in release; dev/flow via `.cargo/config.toml`.
- Symbols: offline `addr2line` on module; build-id debug info from `STILRA_DEBUG_DIRS`/`NIX_DEBUG_INFO_DIRS`; without debug info, function names only.
- Named mappings: `stilra_sys::vma::name`, `vma::regions`, `PR_SET_VMA_ANON_NAME` (silent on old kernels; needs `CONFIG_ANON_VMA_NAME`). Memfds: `anonymous_file_named(c"stilra:<owner>")`. wl_shm pools: `shm:client pid N <comm>`, `create_pool` inode.
- Heap tags: shm, dmabuf, icons, config; gauge: Toplevel icons. Font/glyph caches belong to apps. Coverage gaps: `VK_EXT_device_memory_report` (RADV requires real GPU; absent in dev VM), non-wm allocators and wayland/render/input tags.
