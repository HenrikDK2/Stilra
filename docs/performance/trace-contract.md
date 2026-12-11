# Overview
See [Diagnostics](../behavior/behavior.md#diagnostics) for logs and crashes.

# Process exit tails
- `stilra_trace::profile::flush_on_exit(component)` on the control thread writes active-ring tails to `$XDG_RUNTIME_DIR/stilra/profile/exit/<component>-<pid>-<process_start_ticks>.trace` on normal exit. Spool: 64 tails, 512 records each, 128-byte names. V1 envelope has `capture_id: null`, `pid`, `process_start_ticks`, monotonic `exit_ns`; eviction makes evidence partial.
- Collector binds same-boot tails within the requested interval, trims outside records and copies sidecars. Live export wins for the same process generation; offline reports do not depend on spool retention.

# Seams
- `capture.json`: `capture_id`, `boot_id`, `clock_domain`, `schema_version`, `wm_pid`, `process_start_ticks`. Chrome exports include `processId`, `processStartTicks`, profile clock/window/loss and snapshot-copy metadata.
- Register analyzers in `analyzers()` of `packages/wm/stilra-profile/src/report/mod.rs` with required event kinds and callback `(directory, events, capture, session, coverage, frames)`; publish sidecars before indexing.

# GPU jobs
`State::gpu_profile_submit_id() -> Option<u64>` identifies successful composition. Join by process generation and `submit_id`; `STILRA_PROFILE_GPU=1` enables deep active-recording evidence.

| Chrome event | arg0 | arg1 | arg2 | arg3 |
| --- | --- | --- | --- | --- |
| `gpu-job-submit` | submit ID | frame ID | submit site ID | semaphore wait count |
| `gpu-job-export` | submit ID | 0 | 0 | 0 |
| `gpu-job-fence` | submit ID | kernel signal ns or 0 | 0 | 0 |
| `gpu-job-dependency` | submit ID | surface ID | kernel signal ns or 0 | wait stage mask |
| `gpu-job-test-dependency` | submit ID | host signal call start ns | host signal call end ns | wait stage mask |
| `gpu-job-pass` | submit ID | packed pass and surface IDs | raw start tick | raw end tick |
| `gpu-job-pass-clock` | submit ID | packed pass and surface IDs | endpoint uncertainty ns | duration ns |
| `gpu-job-memory` | submit ID | heap index | estimated usage bytes | estimated budget bytes |
| `gpu-job-allocation` | submit ID | backing bytes | 0 | 0 |
| `gpu-job-submit-delay` | submit ID | 0 | 0 | 0 |
| `gpu-pipeline-create` | submit ID or 0 | 0 | 0 | 0 |
| `gpu-pipeline-cache` | submit ID or 0 | cache hit (0 or 1) | Vulkan format | DRM modifier |

- Submit sites: 1 `record_and_submit` via `Uploads::tuned_output`, 2 standard `hdr::submit`, 3 HDR `hdr::submit`. Packed pass/surface IDs use high/low 32 bits; decode via `gpu_jobs.GPU_JOB_PASSES`.
- Submit/export measure Vulkan calls; fence marks host dispatch. Dependency ends at kernel signal when known; test dependency uses host signal bounds. Preserve raw GPU ticks unless calibrated; uncertainty and duration are ns.
- `gpu_clients.write_evidence(directory, events, capture, session, loss, *, producers=None)` writes `gpu.evidence.json`; join by `submit_id`, `frame_id`, process generation. If capture start ticks absent, use matching wm producer ticks. Register `gpu_clients.analyze` with `gpu_clients.KINDS` and wm loss coverage.
- Submit args: `submit_site_id`, `submit_site`, `dependency_count`, calibrated `submit_to_gpu_start_ns` and `submit_to_gpu_start_uncertainty_ns`. Pass: `pass_name`, `surface_id`, raw `start_tick`/`end_tick` or calibrated `completion_ns`. Fence/dependency: `signal_ns`, `signal_to_wake_ns`, `surface_id`, `stage_mask`, `pending_after_submit_ns`; probe `signal_lower_bound_ns`/`signal_upper_bound_ns`. Memory: `heap_index`, `estimated_usage_bytes`, `estimated_budget_bytes`, `allocated_bytes`. Cache: `hit`, `format`, `modifier`; not driver shader-cache feedback.

# Function attribution
- `record --perf`/`start --perf` enables CPU DWARF and available scheduler off-CPU stacks (which may include wake-to-run delay). `stacks.evidence.json`: `stack-cpu`, `stack-off_cpu`, `args.frames` root-to-leaf function/IP/DSO/inline, `args.period_ns`.
- `stack-frame-window`, `stack-input-window`: owner intervals, `args.cause` and `args.participants` (process/thread generations). `gpu-job-submit` adds `submit_site`; `heap-alloc` gives bytes/frames, `heap-free` closes allocation lifetime.
- Keep CPU sample counts and scheduler durations separate (debug outputs: [profiling](profiling.md#what-the-recording-measures)).

# Input, frame and surface evidence
- `key-dispatch`: protocol_time_ms, key, pressed, source_ns; `key-delivery-surface`: surface_generation, key, serial, dispatch_ns. `pointer-dispatch`: protocol_time_ms, send_motion; `pointer-button-dispatch`: protocol_time_ms, button, pressed; `pointer-delivery-surface`: surface_generation, button (0 motion), reserved, dispatch_ns.
- `output-frame`: frame_id, output_id, refresh_ns, awaits_flip; `frame-compose`: frame_id, runnable_delay_ns, cpu, scheduler_policy; `page-flip`: frame_id, presented_ns, vblank_sequence, backend ID.
- `frame-surface`/`frames.jsonl`: frame_id, output_id, surface_generation, commit_sequence. `first_visible` means earliest confirmed presentation after initial wire commit with loss-free history, null if unavailable. Membership does not prove pixel visibility.
- `surface-presented` uses presented_ns, frame/output IDs and args surface_generation, commit_sequence, first_visible, owner_pid, owner_process_start_ticks; owner from `surface-owner` (Wayland peer, not necessarily X11 producer).
- `attribution.analyze_frames(events, frames, *, coverage=None)` and `attribution.write_evidence(directory, events, frames, capture, *, coverage=None)` join input/commit/readiness/application and presentation; output `frames.evidence.json` with known capture/boot IDs. Supply `client-commit`, `buffer-ready`, `surface-applied`, `surface-queued`, `surface-superseded`, `surface-xwayland` plus input kinds. `input-response` uses dispatch ns as input_id with stage timestamps/status. Collector `frame_evidence.collect_frame_evidence` marks unavailable presentation without feedback.
- `surface-commit` (every validated commit): surface, client pid, flags (bits 0-1 buffer kind 0 none/1 shm/2 dmabuf/3 solid, bit 2 explicit acquire point, bit 3 subsurface, bit 4 synchronized, bit 5 held in a synchronized-subsurface cache), generation. `commit_report.summarize` joins it to the containing `event-handler` span (arg0 token) for per-client wake attribution.
- `surface-queued`: generation, wire commit ns, acquire pending, timing blocked (fenced or timing-held commits only). `surface-superseded`: generation, old/new wire commit ns. `surface-xwayland`: generation, XID, reported producer PID, X11 owner. `surface-superseded` arg0 is the surface id, so `flows.commit_flows` draws old→new commit arrows from it.
- `report.json` `commit_rate` (`commit_report.summarize`; null without `surface-commit` and `event-handler` evidence): `window_s`, `commits`, `commits_per_s`, `wakes`, `wakes_per_s`, `wakes_without_commit`, `wake_tokens[{token,source,count,per_s}]`, `surfaces[{surface_id,app_id,pid,commits,commits_per_s,wakes,commits_per_wake,applied,coalesced,kinds,flags}]`, `clients[{pid,surfaces,commits,commits_per_s,wakes,wakes_per_s,commits_per_wake}]`. `stilra-profile ab` output: `schema_version: 1`, `status` (`pass`|`regression`|`invalid`), `runs`, `min_percent`, `rows[{metric,baseline,candidate,delta_percent,significant,verdict,t?}]` where each side is `{n,mean,stdev,ci95}`.
- `kms-present-mode`: frame, requested/effective flags (bit 0 async, bit 1 VRR), fallback (0 absent, 1 modeset, 2 async refused, 3 VRR unavailable). `kms-test-refused-plane`: frame, suspected plane, fourcc, modifier; plane attribution inferred from failed request.
- `headless-composited`/`fake-kms-frame` carry frame ID; repeat `presentation_basis` in surface records, no hardware mode. `input-dispatch-delay`: dispatch ns/key; GPU submit joins by frame ID.

# Profiler evidence v1
Each producer/analyzer writes `<source>.evidence.json`: `schema_version: 1`, `capture_id`, `boot_id`, `clock_domain: "linux-clock-monotonic"`, `source`, `coverage`, `records`. Copy source identity; Chrome exports are visualization only.

| Record field | Meaning |
| --- | --- |
| `kind` | Stable record name. Kind-specific fields live in `args`. |
| `timestamp_ns`, `duration_ns` | Integer monotonic start and optional interval length, in nanoseconds. |
| `uncertainty_ns` | Conservative absolute error bound for each endpoint. Zero denotes a native clock reading. Missing means unknown. |
| `pid`, `process_start_ticks` | Linux PID in the collector namespace and field 22 of `/proc/PID/stat` in clock ticks. Both required for process joins. |
| `tid`, `thread_start_ticks` | Linux TID and optional field 22 of `/proc/PID/task/TID/stat`. Use both for joins across thread lifetimes. |
| `output_id`, `frame_id`, `input_id` | Compositor output generation, frame sequence within that output, input sequence within the compositor generation. |
| `submit_id`, `allocation_id` | Submit or allocation lifetime sequence within the owning process generation. |

- IDs are u64, unique within scope/capture; cross-process records retain original owner generation. Null/missing means unknown/inapplicable; zero is valid. Recorder lanes are not Linux TIDs.
- Coverage: `status` complete/partial/unavailable, `reason`, `loss` (`dropped`, `overwritten`, `lane_exhausted`), optional `[start_ns,end_ns)` window. Unknown bounds/counts stay unknown; zero requires evidence. Absence proves a negative only in complete, loss-free coverage.
- Convert external clocks only with measured mapping and uncertainty; retain raw ticks otherwise. Join matching capture/boot/clock identities and infer order only across nonoverlapping uncertainty intervals.
- V1 is additive; ignore unknown fields/kinds. Preserve names, types, units, scopes and meanings; incompatible changes require a new version. Unsupported/mismatched evidence is invalid.

# Rolling resource history
Profiling on starts one wm-owned sampler thread (4 Hz default, `STILRA_PROFILE_RESOURCE_HZ` 4–10; no thread while off). It keeps the last 30 s in a fixed ring; a rolling dump writes `[cutoff, now)` (a plain dump the whole ring) to `samples.jsonl` (`profiler.samples.jsonl` beside a collector's own file), including per-tick sampler cost, in the schema `stilra-profile record` writes (`proc.Sampler`), so `resources.summarize_resources` and `memory.summarize` read it unchanged. Timed `record` keeps its collector samples.
- Coverage: wm, each component with a `<display>.profile.<pid>` socket, and the top 4 Wayland client pids by CPU delta known to the wm.
- Tick: `{"mono_ns","system":{},"processes":[…]}`. Process row: collector fields (`pid`, `started`, `name`, `utime`, `stime`, `minor_faults`, `major_faults`, `pss_kib`, `rss_kib`, `memory_rollup_kib {Pss_Anon,Pss_File,Pss_Shmem}`, `gpu_engine_ns`, `gpu_memory_bytes`), `threads` (one aggregate row: `tid`=pid, `name`, summed `voluntary`/`involuntary`), plus `thread_count`, `source` (`stilra`, `component`, `client`) and `heavy` (false: PSS, rollups, GPU carried from an earlier tick; they refresh at 1 Hz, CPU and switches every tick) and `tick_cpu_ns` (sampler-thread CPU the whole tick cost; compare `heavy` and light rows). `memory_mappings` is empty.
- `profiler.json`: `resource_sampler {hz, window_s, ticks, rows, cpu_ns, heavy_ticks, heavy_cpu_ns, light_cpu_ns, elapsed_ns, cpu_percent, ring_bytes_reserved, ring_bytes_resident}`; `loop_block_ns` (the dump's loop-thread time until the worker took over); `trace_rings {reserved_bytes, occupied_bytes, resident_bytes, cap_bytes, overwritten}` for wm (components report `memory:Profiler rings *` counters). Unknown is null.

# Wakeup sources
Each profiled process writes `<component>-<pid>.wakeups.json` (wm: `wm.wakeups.json`): `{"pid","component","window_s","profiler":{"ring_bytes_reserved","ring_bytes_resident","ring_bytes_occupied","sampler":{"hz","ticks","cpu_ns","heavy_ticks","heavy_cpu_ns","light_cpu_ns","elapsed_ns"}},"sources":[{"name","token","total","busy_ns","handler_log2_us":[16 counts],"dispatches","no_work_dispatches","cpu_ns","cpu_max_ns","cpu_p50_ns","cpu_p90_ns","cpu_p99_ns","cpu_p999_ns","per_second":[[mono_ns_of_second,count],…]}]}` for its event loop; `busy_ns` and `handler_log2_us` (bucket n = handlers of 2^(n-1)..2^n µs, 0 = under 1 µs, 15 open-ended) are in-process atomics fed by `event::handler_start/handler_done` (wm `main.rs`; zeros if the loop does not report), with no ring writes; `profiler` is that process's own ring and sampler cost, so the report shows overhead per process. `name` is a registered source name or the Rust type of the registered source (null: unnamed, use `token`); tokens equal to a named token in their high 32 bits count under it unless they carry a name of their own (wm builds before this rule folded `gpu frame fence` and `gpu staging idle` into `gpu complete`; the report names folded trace tokens); epoll timeout is `idle-timeout`. Each ready token returned by `Poll` counts once. Counting runs only while profiling is on (one relaxed load otherwise). Idle attribution intersects the buckets with idle periods.

# Memory snapshot
`memory.snapshot.json`: `{"mono_ns","categories":[{"name","bytes","surface_id","width","height"}],"heap":{"rss_kib","pss_kib","pss_anon_kib","pss_file_kib","pss_shmem_kib"},"surfaces":[{"id","holders":[category,…],"duplicated","bytes"}]}`. `duplicated` marks a surface held in several categories, so the sum of `categories` double counts it. Existing `memory:*` counters stay.

# Surface identity
`surfaces.identity.json`: `{"surfaces":[{"id","app_id","role","pid","exe","process_start_ticks"}]}`. `role` is `toplevel`, `popup`, `layer:<namespace>`, `cursor`, `subsurface` or `other`; titles are never stored. `pid`/`exe` come from the Wayland peer (`exe` is the `/proc/<pid>/exe` basename). Unknown is null.
# Span source map
Maintained in `packages/wm/stilra-profile/src/spanmap/`; `cargo test -p stilra-profile evaluate` fails when a name, file or function drifts. Kind `cpu` is main-thread work, `wait` an asynchronous wait that is not CPU, `marker` evidence only. Entries are `file::function` under `packages/wm/wm/src/`, or `crate/src/file::function` for other crates under `packages/wm/`.

| Name | Kind | Stage | Entry points |
| --- | --- | --- | --- |
| `event-handler` | cpu | dispatch | `run.rs::run` |
| `client-commit` | cpu | client-commit | `handlers/surface/subcompositor.rs::commit`, `handlers/surface/shm.rs::copy_damage` |
| `commit-schedule` | cpu | client-commit | `handlers/surface/commit_timing.rs::schedule_commits` |
| `prepare-draw` | cpu | scene | `state/pass.rs::before_draw` |
| `wayland-flush` | cpu | dispatch | `state/pass.rs::flush_wayland` |
| `compose` | cpu | compose | `render/entry.rs::compose` |
| `damage` | cpu | compose | `render/gpu/mod.rs::merge_dirty` |
| `upload` | cpu | compose | `render/gpu/compose.rs::draw_scene` |
| `blur` | cpu | compose | `render/gpu/compose.rs::draw_scene` |
| `scale` | cpu | compose | `state/scaled.rs::finish_scaled_import` |
| `icc` | cpu | compose | `render/gpu/color.rs::upload` |
| `record` | cpu | compose | `render/gpu/compose.rs::record_and_submit` |
| `submit` | cpu | compose | `render/gpu/compose.rs::record_and_submit` |
| `fence` | wait | compose | `render/gpu/kms.rs::kms_compose`, `render/gpu/mod.rs::headless_compose` |
| `frame-callbacks` | cpu | frame-callbacks | `state/frame_callbacks.rs::callbacks` |
| `presentation-feedback` | cpu | flip | `backend/kms/timing.rs::complete` |
| `surface-scene` | cpu | scene | `render/gpu/scene.rs::draw` |
| `frame-paint-area` | marker | scene | `render/gpu/scene.rs::paint_rects` |
| `surface-import` | cpu | surface-import | `render/gpu/dmabuf.rs::sample` |
| `surface-cpu-conversion` | cpu | surface-import | `handlers/surface/linux_dmabuf_yuv.rs::import_yuv` |
| `surface-resample` | cpu | surface-import | `wm-profile-probe/src/surfaces.rs::resample` |
| `surface-readback` | cpu | surface-import | `handlers/surface/linux_dmabuf_import.rs::profile_readback` |
| `surface-full-upload` | cpu | upload | `wm-gpu/src/lib.rs::upload_damage` |
| `surface-damage-upload` | cpu | upload | `wm-gpu/src/lib.rs::upload_damage` |
| `surface-upload-path` | marker | upload | `wm-profile-probe/src/surfaces.rs::upload_routes` |
| `control-handler` | cpu | evidence | `libs/support/trace/src/profile/control.rs::dispatch_deferred` |
| `dump-block` | cpu | evidence | `libs/support/trace/src/profile/recorder/pending.rs::backfill_interval` |
| `capture-readback` | cpu | capture | `render/gpu/capture.rs::finish_gpu_capture` |
| `syncobj-wait` | wait | client-commit | `handlers/surface/linux_dmabuf_fence.rs::defer_dma` |
| `repaint-wait` | wait | pacing | `backend/kms/pacing.rs::profile_wait` |
| `repaint-scheduled` | marker | pacing | `backend/kms/pacing.rs::wait_for_repaint` |
| `surface-buffer` | marker | evidence | `profile/surfaces.rs::attachment` |
| `surface-buffer-geometry` | marker | evidence | `profile/surfaces.rs::attachment` |
| `surface-lazy-gate` | marker | evidence | `wm-profile-probe/src/surfaces.rs::lazy_gate` |
| `shm-route` | marker | evidence | `state/shm_gpu.rs::route` |
| `surface-buffer-viewport` | marker | evidence | `profile/surfaces.rs::attachment` |
| `surface-oversized` | marker | evidence | `wm-profile-probe/src/surfaces.rs::oversized` |
| `surface-viewport-fallback` | marker | evidence | `wm-profile-probe/src/surfaces.rs::viewport_fallback` |
| `surface-client` | marker | evidence | `profile/surfaces.rs::attachment` |
| `surface-applied` | marker | evidence | `profile/surfaces.rs::applied` |
| `surface-commit` | marker | evidence | `profile/surfaces.rs::committed` |
| `commit-copy` | cpu | client-commit | `state/shm.rs::copy_shm_damage`, `state/lazy.rs::commit_lazily`, `state/shm_gpu.rs::commit_from_client_pages` |
| `surface-owner` | marker | evidence | `trace.rs::trace_frame` |

Emitted each composed frame: `frame-paint-area` instant: arg0 frame id, arg1 painted pixels (background plus surface draws after occlusion), arg2 damaged pixels, arg3 output id (0 for the single composed output).

Arguments: `control-handler` arg0 request bytes (loop-thread block per control command; a dump's own handler span lands in the next capture). `dump-block` is backfilled into the dump's own capture: loop-thread time from dump start to queueing the worker (`profiler.json` `loop_block_ns` adds the rest). `surface-*-upload` arg0 surface, arg1 bytes, arg2 rect count, arg3 staging pool hits (high 32 bits) and misses (low 32): commit pool on lazy surfaces, frame staging chunks on CPU-written (compose/HDR) uploads, 0/0 for pinned-only. `surface-upload-path` arg1 staged bytes, arg2 bytes copied on the GPU from pinned client pages. The report adds staged/pinned bytes and `gpu-upload-surface` copy ms per surface. `surface-lazy-gate` arg1 mask (bits in `state/lazy.rs::gate`); the report aggregates bits per app. `surface-buffer-viewport` arg1 surface-coordinate damage pixels before mapping, arg2 `x<<32|y`, arg3 `w<<32|h` of the buffer rect after viewport, scale and transform. `surface-viewport-fallback` arg1 reason (1 geometry changed this commit, 2 buffer size unknown, 3 geometry does not fit the buffer), arg2 surface damage pixels. `surface-oversized` (WM-16, once per size) arg1 width, arg2 height, arg3 texture edge limit.

`shm-route` (one per large shm commit when udmabuf imports are on) arg0 surface, arg1 stage (0 prepare, 1 apply), arg2 0 when the GPU copies from client pages else the reason code (`render/gpu/shm_holds/miss.rs`), arg3 buffer bytes. The report lists CPU-copied surfaces with reasons (`shm_routes`).

Optional events used when a wm build emits them, otherwise listed as missing evidence:

- `focus-change`: arg0 previous surface, arg1 new surface, arg2 cause (0 keyboard, 1 pointer, 2 other)
- `window-grab`: span: arg0 window id, arg1 mode (0 move, 1 resize), arg2 surface; covers the drag
- `commit-copy`: span: arg0 surface, arg1 bytes written to the retained copy or staging after row-diff and commit merging (row-diff still reads every declared row once), arg2 declared damage pixels, arg3 path (0 shm, 1 dmabuf, 2 rows copied off the loop, 3 shm held for the frame's GPU copy from the client's pages: arg1 0)
