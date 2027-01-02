# Trace contract

Fields, joins and attribution limits for the [profiler](../development/profiling.md). Related: [profiling](../development/profiling.md) (work counters, services, resources), [logs and crashes](../usage/troubleshooting.md#troubleshooting).

# Process exit tails

- Normal exit: control-thread `stilra_trace::profile::flush_on_exit(component)` exports active-ring tails to `$XDG_RUNTIME_DIR/stilra/profile/exit/<component>-<pid>-<process_start_ticks>.trace`. Spool: 64 tails, 512 records/tail, 128-byte names. V1: `capture_id: null`, `pid`, `process_start_ticks`, monotonic `exit_ns`; eviction = partial evidence.
- Collector binds same-boot tails, trims to interval, copies sidecars. Live export wins per process generation; offline reports need no spool.

# Seams

- `capture.json`: `capture_id`, `boot_id`, `clock_domain`, `schema_version`, `wm_pid`, `process_start_ticks`. Chrome exports: `processId`, `processStartTicks`, profile clock/window/loss and snapshot-copy metadata.
- Diagnostic logs must match the compositor PID and role. Rows before sampled process starts are excluded when boot and wall timestamps are available. A new compositor startup clears earlier renderer and configuration details.
- [`report::analyzers`](../../packages/stilra-wm/profile-report-cli/src/report/mod.rs): required kinds, callback `(directory, events, capture, session, coverage, frames)`; sidecars before indexing.

- Timed captures check components seen at start or dump. A successful sync without a nonempty regular trace file still appears in `missing_component_dumps`.
- Startup reports retain measured launch times when marks fail. Per-run `cold_phase_coverage` and `warm_phase_coverage` record entry and first commit (null for compositor-start runs). Phase comparisons require the same ordered boundaries throughout both lanes. Missing instruction counts break the interval.

# GPU jobs

`State::gpu_profile_submit_id() -> Option<u64>`: successful compose; identity = process generation + `submit_id`. Every recording (CLI, profile key, `STILRA_PROFILE=1`) collects deep GPU evidence; `STILRA_PROFILE_GPU=1` is redundant but accepted.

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

- Submit sites: 1 `record_and_submit` via `Uploads::tuned_output`, 2 standard `hdr::submit`, 3 HDR `hdr::submit`. Packed pass/surface IDs: high/low 32 bits (`gpu_jobs::GPU_JOB_PASSES`).
- Submit/export = Vulkan call spans; fence = host dispatch. Dependency ends at known kernel signal; test uses host signal bounds. Raw GPU ticks unless calibrated; uncertainty/duration ns.
- [`gpu_clients::analyze`](../../packages/stilra-wm/profile-gpu/src/gpu_clients/mod.rs) calls `gpu_jobs::write_evidence` → `gpu.evidence.json`; join keys: `submit_id`, `frame_id`, process generation. Report uses wm producer start ticks in capture metadata. Registered kinds: `gpu_clients::KINDS`; loss: wm coverage.
- Submit args: `submit_site_id`, `submit_site`, `dependency_count`, calibrated `submit_to_gpu_start_ns` and `submit_to_gpu_start_uncertainty_ns`. Pass: `pass_name`, `surface_id`, raw `start_tick`/`end_tick` or calibrated `completion_ns`. Fence/dependency: `signal_ns`, `signal_to_wake_ns`, `surface_id`, `stage_mask`, `pending_after_submit_ns`; probe `signal_lower_bound_ns`/`signal_upper_bound_ns`. Memory: `heap_index`, `estimated_usage_bytes`, `estimated_budget_bytes`, `allocated_bytes`. Cache: `hit`, `format`, `modifier`; not driver shader-cache feedback.

# GPU sim

The wm drains Vulkan-layer counters once per frame into instants `gpu-sim`, `gpu-sim-data` and `gpu-sim-cost`. Reports list them under `work_costs["gpu sim"]` as `gpu.sim.passes`, `draws`, `pipeline_binds`, `barriers`, `transitions`, `descriptor_updates`, `upload_bytes`, `copy_bytes` (4 B per texel), `shm_import_bytes`, `shaded_px` (min of viewport and scissor per draw) and `render_cpu_ns` (time in submit; secondary). `just stress` shows per-second rates. All are simulated: lavapipe, unconfirmed on owner hardware. Command interception, per-submit timing and `gpu-sim*` draining only activate on lavapipe, in `stilra-sys-vulkan-pipelines` unit tests, or after `vk::sim_counters::register_bench()` (called before opening the device/pipeline), leaving hardware GPUs uninstrumented.

# Function attribution

- `start --perf`: CPU DWARF + available scheduler off-CPU stacks (may include wake-to-run). `stacks.evidence.json`: `stack-cpu`, `stack-off_cpu`, `args.frames` root-to-leaf function/IP/DSO/inline, `args.period_ns`.
- `stack-frame-window`, `stack-input-window`: owner intervals, `args.cause` and `args.participants` (process/thread generations). `gpu-job-submit` adds `submit_site`; `heap-alloc` gives bytes/frames, `heap-free` closes allocation lifetime.
- CPU sample counts ≠ scheduler durations ([debug info](../development/profiling.md#interpretation)).

# Input, frame and surface evidence

- Keyboard: opaque observation sequence above 32-bit button range joins EV_KEY `evdev-input` arg2 to dispatch, delay, delivery, `key_in`, `keyboard-queued`. No keycodes (including lock/auth/routed devices). Old captures may contain typed keys: sensitive.
- `key-dispatch`: protocol_time_ms, input_id, pressed, source_ns; `key-delivery-surface`: surface_generation, input_id, serial, dispatch_ns. `pointer-dispatch`: protocol_time_ms, send_motion; `pointer-button-dispatch`: protocol_time_ms, button, pressed; `pointer-delivery-surface`: surface_generation, button (0 motion), reserved, dispatch_ns.
- `output-frame`: frame_id, output_id, refresh_ns, awaits_flip; `frame-compose`: frame_id, runnable_delay_ns, cpu, scheduler_policy; `page-flip`: frame_id, presented_ns, vblank_sequence, backend ID.
- `frame-surface`/`frames.jsonl`: frame_id, output_id, surface_generation, commit_sequence. `first_visible`: earliest confirmed presentation after initial wire commit with loss-free history, else null if unavailable. Membership ≠ pixel visibility.
- `surface-presented`: presented_ns, frame/output IDs, args surface_generation, commit_sequence, first_visible, owner_pid, owner_process_start_ticks; owner: `surface-owner` (Wayland peer, not necessarily X11 producer).
- [`attribution::links::analyze_frames`](../../packages/stilra-wm/profile-gpu/src/attribution/links.rs) and `attribution::write_evidence` join input/commit/readiness/application/presentation → `frames.evidence.json` with known capture/boot IDs. Inputs: `client-commit`, `buffer-ready`, `surface-applied`, `surface-queued`, `surface-superseded`, `surface-xwayland` plus input kinds. `input-response` uses dispatch ns as input_id with stage timestamps/status. `attribution::collect_frame_evidence` marks presentation unavailable without feedback.
- `surface-commit` (every validated commit): surface, client pid, flags (bits 0-1 buffer kind 0 none/1 shm/2 dmabuf/3 solid, bit 2 explicit acquire point, bit 3 subsurface, bit 4 synchronized, bit 5 held in a synchronized-subsurface cache), generation.
- `surface-queued`: generation, wire commit ns, acquire pending, timing blocked (only fenced/timing-held commits). `surface-superseded`: generation, old/new wire commit ns. `surface-xwayland`: generation, XID, reported producer PID, X11 owner. `surface-superseded` arg0 = surface id (`flows::commit_flows` old→new).
- `kms-present-mode`: frame, requested/effective flags (bit 0 async, bit 1 VRR), fallback (0 absent, 1 modeset, 2 async refused, 3 VRR unavailable). `kms-test-refused-plane`: frame, suspected plane, fourcc, modifier; plane inferred from failed request.
- `headless-composited`/`fake-kms-frame`: frame ID; repeat `presentation_basis` in surface records, no hardware mode. `input-dispatch-delay`: dispatch ns/input_id; GPU submit joins by frame ID.

# Profiler evidence v1

Producer/analyzer `<source>.evidence.json`: `schema_version: 1`, `capture_id`, `boot_id`, `clock_domain: "linux-clock-monotonic"`, `source`, `coverage`, `records`. Source identity is preserved; Chrome exports are view-only.

| Record field | Meaning |
| --- | --- |
| `kind` | Stable name; kind-specific fields in `args`. |
| `timestamp_ns`, `duration_ns` | Integer monotonic start/optional duration, ns. |
| `uncertainty_ns` | Conservative absolute error per endpoint; zero = native clock, missing = unknown. |
| `pid`, `process_start_ticks` | Linux PID (collector namespace) + field 22 of `/proc/PID/stat` (clock ticks); join both. |
| `tid`, `thread_start_ticks` | Linux TID + optional field 22 of `/proc/PID/task/TID/stat`; join both across thread lifetimes. |
| `output_id`, `frame_id`, `input_id` | Output generation, frame sequence per output, input sequence per compositor generation. |
| `submit_id`, `allocation_id` | Submit/allocation lifetime sequence per owner process generation. |

- u64 IDs unique per scope/capture; cross-process records retain owner generation. Null/missing = unknown/inapplicable; zero valid. Lanes ≠ Linux TIDs.
- Coverage: `status` complete/partial/unavailable, `reason`, `loss` (`dropped`, `overwritten`, `lane_exhausted`), optional `[start_ns,end_ns)`. Unknown bounds/counts stay unknown; zero needs evidence. Absence proves negative only with complete loss-free coverage.
- External clocks: measured mapping/uncertainty or raw ticks. Joins require matching capture/boot/clock; only disjoint uncertainty intervals establish order.
- V1 is additive: unknown fields/kinds are ignored. Names/types/units/scopes/meaning are stable within a version. Unsupported/mismatched evidence is invalid.

# Rolling resource history

Profiling on: one wm sampler thread (4 Hz default, `STILRA_PROFILE_RESOURCE_HZ` 4–10; none off), 30 s ring. Rolling dump `[cutoff, now)`, plain dump full ring → `samples.jsonl` (`profiler.samples.jsonl` beside collector file), incl. tick cost. Extends the collector's `proc::Sampler` schema; the collector's own `samples.jsonl` stays untouched. Cache size is measured at start and stop. Intermediate rows carry `cache_bytes: null`.

- Coverage: wm, components with `<display>.profile.<pid>` socket, top four across all known Wayland clients by smoothed CPU delta, with discovery order breaking ties. First selection initializes memory and switch counters even between heavy ticks.
- Tick: `{"mono_ns","system":{},"processes":[…]}`. Process row: collector fields (`pid`, `started`, `name`, `utime`, `stime`, `minor_faults`, `major_faults`, `pss_kib`, `rss_kib`, `memory_rollup_kib {Pss_Anon,Pss_File,Pss_Shmem}`, `gpu_engine_ns`, `gpu_memory_bytes`), `threads` (aggregate: `tid`=pid, `name`, summed `voluntary`/`involuntary`), plus `thread_count`, `source` (`stilra`, `component`, `client`) and `heavy` (false: cached memory/switches/GPU; CPU every tick, heavy reads 1 Hz while busy and rollups every fifth heavy tick; idle cadence: [profiling](../development/profiling.md#interpretation)) and `tick_cpu_ns` (whole-tick sampler CPU, distinguished by `heavy`/light). Client rows use RSS without a PSS rollup. `memory_mappings` is empty.
- `pss_mono_ns` dates the successful rollup tick. A value earlier than `mono_ns` means cached PSS, even on a heavy tick. Client rows and failed reads have null PSS and timestamp. Measured zero remains zero. Older recordings lack timestamps and ambiguous zeros count as missing.
- `report.json` → `memory.sampled_pss` compares the first and last rolling ticks. Each shows up to 16 processes ranked by PSS. Totals include all sampled WM and component rows and require complete measurements. The matched change requires newer readings for every shared PID and start tick. Check membership and age before comparing. A stationary pointer does not establish idle. Idle detection requires a frame gap of at least two seconds.
- Rolling GPU reads deduplicate descriptors by `(drm-pdev, drm-client-id)` within a process. Fixed storage holds sixteen client identities, two engines and four memory regions, with 24-byte names. `rolling/aggregate/drm-<category>-<region>` preserves total, shared, resident, active and purgeable bytes separately. Deprecated `drm-memory-<region>` aliases resident; conflicting aliases are unavailable. Missing metrics remain unavailable; measured zero is retained. These aggregates are not private ownership or card-level VRAM totals.
- `gpu_fdinfo` records observation/inventory timestamps, fixed limits, truncation reasons and per-category coverage. Rolling rows explicitly report process-region aggregation; missing client counters and incomplete inventories remain visible as partial evidence. Descriptor discovery runs on a process's first selected heavy sample, retries an empty first scan on its second, then repeats every thirty selected heavy samples. PID generations reset that state. Explicit recordings retain DRM-client identity. See [memory interpretation](../development/profiling.md#memory) before comparing residency; shared buffers can overlap across clients and processes.
- Reports leave aggregate GPU-engine intervals unknown if either endpoint reports engine, client, descriptor, identity or read incompleteness. Process aggregation and memory-only limits do not invalidate engine deltas. Raw maps remain available; older `gpu_counter_flags` are interpreted only without rich metadata.
- `profile::start_with(Settings {ring_mib, spill, heap_sample_kib})` starts a recording; `start()` uses the defaults. The process's first recording fixes ring size and spilling (`spill` = `STILRA_PROFILE=1` for one capture: a stop frees its segments and keeps only the unsealed tail in memory); `heap_sample_kib` re-arms the sampler each start. `STILRA_PROFILE_RING_MIB` and `STILRA_HEAP_SAMPLE_KIB` win. `lost_events()` counts overwritten, dropped and unlaned events; `started_ns()` is the recording start (a dump cutoff at or before it links the segments). Test binaries that set these variables use `stilra_sys::process_env`, never their own `unsafe`.
- Deferred snapshots pin worker events and loss counts together. The merge reserves space for in-window chunks and worker tails before copying. Failed session writes count lost samples; `write_session_status` with `queued_bytes` below `ram_flush_bytes` means the writer is idle. Incomplete segment exports fail before index publication.
- Legacy trace `reserved_bytes` is a future capacity limit, not a virtual address reservation; trace `resident_bytes` is allocated vector capacity, and `occupied_bytes` is stored event payload. Resource-sampler `ring_bytes_reserved` is allocated vector capacity; its `ring_bytes_resident` is occupied row payload. None measures kernel RSS/PSS.
- Lane storage (`profile-lane-packed`): 56-byte records, name interned to an id, instead of 88-byte `Sample`s; same events, same slot count. Dump (`profile-dump-freeze`): the control thread's lanes move into shared read-only chunks, so the loop thread copies nothing; a lane keeps frozen chunks until what remains still fills its budget (at most one chunk over).
- `profiler.json`: `resource_sampler {hz, window_s, ticks, rows, cpu_ns, heavy_ticks, heavy_cpu_ns, light_cpu_ns, elapsed_ns, cpu_percent, ring_bytes_reserved, ring_bytes_resident}`; `loop_block_ns` (dump loop-thread time until worker takeover); `trace_rings {reserved_bytes, occupied_bytes, resident_bytes, cap_bytes, overwritten}` for wm (components: `memory:Profiler rings *` counters). Unknown = null.
- The WM writes the same sampler export it uses for VRAM, retaining the rolling cutoff. A timed collector owns `samples.jsonl`, so the WM writes its ring to `profiler.samples.jsonl` alongside it. Scanout growth, unavailable frames and import failures reset at recording start. Image count reflects current state. Rolling cuts within one recording share its counter history.
- Phase windows arrive during analysis. `report.json` exposes `extras.profiler.vram.phases` from whole sample windows inside validated phases, for the matching WM lifetime. Peak and end remain null without readings. The original WM dump can have an empty phase list.
- `profiler.json` gauges (static counters, no sampling cost): `vram {peak_bytes, end_bytes, samples, phases[{name,peak_bytes,end_bytes,samples}]}` from the sampler ring's wm `drm-resident-vram` (end = last sample; phases need `stress.phases.json` windows); `scanout {images, grow_events, no_free_image_frames}`; `shm_routes[{step, errno, width, height, bytes, format, driver, count}]` per failed import route (512 keys max); `cpu_sampler {status, hz, rows, stacks, dropped_rows, lost_samples, uncovered_threads, kernel_included, kernel_samples, running_ns}` (nulls without a sampler). Kernel counts cover retained rows. Elapsed sampling time freezes at stop. Missing thread accounting is null. stress-batch reports `wm VRAM MiB (peak)` and `(end of run)` as veto metrics. Lavapipe VRAM is simulated.
- `profiler.json` `gauges {n, p50_ns, p99_ns, p999_ns}`: `input_to_photon` per `keyboard`/`mouse` (evdev stamp to the first flip of the linked response) and `other` (next flip within 250 ms); `frame_pacing {frames, missed_vblanks, judder, p99_ns, p999_ns}` (judder: interval change beyond one refresh); `time_to_interactive` (launcher-open, workspace-switch from `ux-request` kinds; file-manager-open, portal-dialog, notification from first commit of the app-id surface); `session_transitions` (resume, vt-switch, output-hotplug, mode-change from `ux-request`; greeter-ready, login-first-frame when their session records one). Spans end at the first presented frame. Batch veto metrics read them.

# Wakeup sources

Each profiled process writes `<component>-<pid>.wakeups.json` (wm: `wm.wakeups.json`): `{"pid","component","window_s","profiler":{"ring_bytes_reserved","ring_bytes_resident","ring_bytes_occupied","sampler":{"hz","ticks","cpu_ns","heavy_ticks","heavy_cpu_ns","light_cpu_ns","elapsed_ns"}},"sources":[{"name","token","total","busy_ns","handler_log2_us":[16 counts],"dispatches","no_work_dispatches","cpu_ns","cpu_max_ns","cpu_p50_ns","cpu_p90_ns","cpu_p99_ns","cpu_p999_ns","per_second":[[mono_ns_of_second,count],…]}]}` for its loop. `busy_ns`/`handler_log2_us` (bucket n: 2^(n-1)..2^n µs, 0 <1 µs, 15 open-ended): atomics from `event::handler_start/handler_done` (wm `main.rs`; zero if unreported), no ring writes. `profiler`: own ring/sampler cost per process. `name`: registered name or Rust source type (null: `token`). Fold tokens by named high 32 bits unless separately named (old wm folded `gpu frame fence`/`gpu staging idle` into `gpu complete`; report marks folds); epoll timeout = `idle-timeout`. Count each ready `Poll` token once only while profiling (else one relaxed load). Idle attribution: bucket/idle overlap.

# Memory snapshot

`memory.snapshot.json`: `{"mono_ns","categories":[{"name","bytes","surface_id","width","height"}],"heap":{"rss_kib","pss_kib","pss_anon_kib","pss_file_kib","pss_shmem_kib"},"surfaces":[{"id","holders":[category,…],"duplicated","bytes"}]}`. `duplicated`: surface in multiple categories; summing `categories` double-counts. `memory:*` counters remain available. `kernel.libraries[{path,mappings,size_kib,rss_kib,pss_kib}]` groups file-backed smaps mappings per library by PSS (memfd, dev, SysV and anon inodes excluded). `client_peaks[{client,peak_bytes,surfaces}]`: highest per-sample surface byte sum per client type (app id, else exe basename, else role).

New dumps supply `page_size` in bytes for allocation rounding. Older dumps use the analysis host page size, marked `analysis_host_estimate`. Measured PSS remains separate. Legacy numeric heap fields can encode a missing reading as zero. Use the nullable observations to distinguish unknowns.

New snapshots also carry `schema_version: 1`, `pid`, `process_start_ticks`, the monotonic `clock_domain`, `pre_copy` and `observation_windows`. `pre_copy` freezes a lightweight rollup and allocator reading before trace copying. Its `sample_start_ns`/`sample_end_ns` bound the observation; `heap` has nullable RSS, PSS, anonymous/file/shared PSS, Swap and SwapPss in KiB. Allocator fields use bytes. `late_heap` reads the same nullable fields during serialization. The legacy `heap` object retains its old missing-as-zero behavior; new comparisons pair only `pre_copy.heap` with `late_heap`.

`observation_windows` bounds the actual gauge, full kernel-map, late heap-rollup, allocator and sampled heap-site observations separately. They do not describe one simultaneous state. Pairing requires matching process generation, known clock and ordered windows. These retained differences do not measure temporary allocation peaks or isolate profiler activity.

# Memory checkpoints

- `stress.phases.json` v1: `schema_version`, `wm_pid`, `phases[{name,start_ns,end_ns,before,after}]`. Completed phases are persisted atomically as they finish; a later failure leaves those observations, while overall run success remains in the stress manifest. The workload interval is `[start_ns,end_ns)`; boundary reads occur outside it. Checkpoints carry integer `read_start_ns`/`read_end_ns`, `pid`/`process_start_ticks`, optional `rss_kib`, `pss_kib`, `private_kib`, `shared_kib`, `swap_kib`, `swap_pss_kib`, cumulative `minor_faults`/`major_faults`, host context and an optional `owner_checkpoint` ID/error. Private/shared totals require both their clean and dirty components. Unknown fields are null; zero is a reading.
- Host context uses KiB for available RAM and swap capacity/free space, pages for cumulative swap-in/out, and microseconds for memory/I/O PSI totals. These are host observations, not WM attribution. Counter deltas require monotonic nondecreasing readings; process deltas also require matching PID and start ticks. Signed residency changes may be negative.
- `memory-stats-<id>.json` v1 is a lightweight WM owner observation, exported over the existing private profile control socket by `memory-stats <id> <absolute-directory>`. Fields include `id`, process generation, `clock_domain: "linux-clock-monotonic"`, `sample_start_ns`/`sample_end_ns`, `coverage`, `gauges`, allocator scalars and profiler storage. Each gauge has `name`, `basis`, `owner_kind`, `owner_id`, `bytes`, dimensions and available surface state. At most 4096 rows are stored; truncation means partial coverage. Missing owners establish absence only in complete, compatible observations.
- Surface observations include available map/commit generations and mapped/lazy state. Reserved or unmatched renderer texture IDs use `renderer_texture`, not `surface`. Profiler storage distinguishes trace capacity limit, allocation and occupancy, resource-sampler allocated capacity/occupancy, and checkpoint row/identity capacities; these capacities are not residency measurements. Collector `owner_request_start_ns`/`owner_request_end_ns` bound the request and completed-file acknowledgment.
- Owner export reads existing state without a trace snapshot, heap-site aggregation, GPU wait, trim or pool sweep. Buffer capacities, logical image spans, resident-page estimates, Vulkan allocations and driver heap estimates have distinct bases and may overlap. Allocator free space is retained allocator capacity, not necessarily resident or immediately releasable RAM.
- `capture.json.dump_memory` brackets the synchronous WM dump with lightweight procfs readings. Post-dump deltas describe retention across that operation, not its transient peak or an exact profiler-only correction. Other client work can continue during saving.
- `memory-diagnostics.json`/`.md` summarize phase boundaries, interior periodic observations, owner changes, pressure and dump evidence. `report.json.memory.phase_diagnostics` embeds the structured result; the existing `memory.diagnostics` allocation-series array is unchanged. Periodic peaks require an observation inside the phase and are not continuous maxima. Older captures keep unavailable new evidence. Raw checkpoint files travel in profile/stress archives and support offline rebuilding.

# Surface identity

`surfaces.identity.json`: `{"surfaces":[{"id","app_id","role","pid","exe","process_start_ticks"}]}`. `role` is `toplevel`, `popup`, `layer:<namespace>`, `cursor`, `subsurface` or `other`; never store titles. `pid`/`exe`: Wayland peer (`exe`: `/proc/<pid>/exe` basename); unknown = null.

# Span source map

[`spanmap`](../../packages/stilra-wm/profile-frames/src/spanmap/mod.rs); evaluation checks detect name/file/function drift. `cpu`: work classification, measured as [elapsed self-time](profiler-rules.md#time-attribution); `wait`: async spans excluded from CPU rules; `marker`: evidence only. `file::function` relative to `packages/stilra-wm/main/src/`, else `crate/src/file::function` to `packages/stilra-wm/`.

| Name | Kind | Stage | Entry points |
| --- | --- | --- | --- |
| `event-handler` | cpu | dispatch | `run/live.rs::pass` |
| `client-commit` | cpu | client-commit | `commit-apply/src/subsurfaces.rs::commit`, `buffer/src/shm.rs::copy_damage` |
| `commit-schedule` | cpu | client-commit | `commit-apply/src/timing.rs::schedule_commits` |
| `prepare-draw` | cpu | scene | `handlers/pass.rs::before_draw` |
| `wayland-flush` | cpu | dispatch | `handlers/pass.rs::flush_wayland` |
| `compose` | cpu | compose | `render/src/entry.rs::compose` |
| `damage` | cpu | compose | `gpu-frame/src/frame_plan.rs::merge_dirty` |
| `upload` | cpu | compose | `gpu-frame/src/compose.rs::draw_scene` |
| `blur` | cpu | compose | `gpu-frame/src/compose.rs::draw_scene` |
| `scale` | cpu | compose | `commit/scaled.rs::finish_scaled_import` |
| `icc` | cpu | compose | `render/gpu/color.rs::upload` |
| `record` | cpu | compose | `gpu-frame/src/compose/submit.rs::record_and_submit` |
| `submit` | cpu | compose | `gpu-frame/src/compose/submit.rs::record_and_submit` |
| `fence` | wait | compose | `gpu-frame/src/kms.rs::kms_compose`, `gpu-frame/src/frame_loop.rs::headless_compose` |
| `frame-callbacks` | cpu | frame-callbacks | `render/src/frame_callbacks.rs::callbacks` |
| `presentation-feedback` | cpu | flip | `backend-kms/src/timing.rs::complete` |
| `surface-scene` | cpu | scene | `gpu-scene/src/scene/draw.rs::draw` |
| `focus-change` | marker | evidence | `profile/surfaces.rs::profile_focus_change` |
| `window-grab` | cpu | evidence | `profile/surfaces.rs::set_drag` |
| `frame-paint-area` | marker | scene | `gpu-scene/src/scene.rs::paint_rects` |
| `surface-import` | cpu | surface-import | `gpu-frame/src/dmabuf/sample.rs::sample` |
| `surface-cpu-conversion` | cpu | surface-import | `commit/dmabuf/yuv.rs::import_yuv` |
| `surface-resample` | cpu | surface-import | `profile-probe/src/surfaces.rs::resample` |
| `surface-readback` | cpu | surface-import | `commit/dmabuf/import.rs::profile_readback` |
| `surface-full-upload` | cpu | upload | `gpu/src/lib.rs::upload_damage` |
| `surface-damage-upload` | cpu | upload | `gpu/src/lib.rs::upload_damage` |
| `surface-upload-path` | marker | upload | `profile-probe/src/surfaces.rs::upload_routes` |
| `control-handler` | cpu | evidence | `libs/support/trace/src/profile/control.rs::dispatch_deferred` |
| `dump-block` | cpu | evidence | `libs/support/trace/src/profile/recorder/pending.rs::backfill_interval` |
| `capture-readback` | cpu | capture | `render/gpu_capture.rs::finish_gpu_capture` |
| `syncobj-wait` | wait | client-commit | `surface-proto/src/dmabuf_fence.rs::defer_dma_with` |
| `repaint-wait` | wait | pacing | `backend-kms/src/pacing.rs::profile_wait` |
| `repaint-scheduled` | marker | pacing | `backend-kms/src/pacing.rs::wait_for_repaint` |
| `surface-buffer` | marker | evidence | `profile/surfaces.rs::attachment` |
| `surface-buffer-geometry` | marker | evidence | `profile/surfaces.rs::attachment` |
| `surface-lazy-gate` | marker | evidence | `profile-probe/src/surfaces.rs::lazy_gate` |
| `shm-route` | marker | evidence | `commit/shm_gpu.rs::route` |
| `pixel-lease-wait` | marker | evidence | `capture/times.rs::note_lease_waits` |
| `surface-buffer-viewport` | marker | evidence | `profile/surfaces.rs::attachment` |
| `surface-oversized` | marker | evidence | `profile-probe/src/surfaces.rs::oversized` |
| `surface-viewport-fallback` | marker | evidence | `profile-probe/src/surfaces.rs::viewport_fallback` |
| `surface-client` | marker | evidence | `profile/surfaces.rs::attachment` |
| `surface-applied` | marker | evidence | `profile/surfaces.rs::applied` |
| `surface-commit` | marker | evidence | `profile/surfaces.rs::committed` |
| `commit-copy` | cpu | client-commit | `commit/shm.rs::copy_shm_damage`, `commit/lazy.rs::commit_lazily` |
| `surface-owner` | marker | evidence | `trace.rs::trace_frame` |

Per composed frame `frame-paint-area` instant: arg0 frame id, arg1 painted px (background + surfaces after occlusion), arg2 damaged px, arg3 output id (0 single composed output).

Arguments:

- `control-handler` arg0 request bytes (loop block/command; dump handler span in next capture). `dump-block` in own capture: loop time dump start→worker queue (`profiler.json` `loop_block_ns` adds rest).
- `surface-*-upload`: arg0 surface, arg1 bytes, arg2 rect count, arg3 staging hits/misses (high/low 32 bits): lazy commit pool, CPU-written compose/HDR frame chunks, 0/0 pinned-only. `surface-upload-path` arg1 staged bytes, arg2 GPU-copied pinned client bytes; report contains both + `gpu-upload-surface` copy ms per surface.
- `surface-lazy-gate` arg1 mask (`commit/lazy.rs::gate`), aggregated by app. `surface-buffer-viewport` arg1 surface damage px before mapping, arg2 `x<<32|y`, arg3 `w<<32|h` after viewport/scale/transform. `surface-viewport-fallback` arg1 reason (1 geometry changed this commit, 2 unknown buffer size, 3 geometry does not fit buffer), arg2 surface damage px. `surface-oversized` (WM-16, once/size) arg1 width, arg2 height, arg3 texture edge limit.

`shm-route` (large SHM commits with udmabuf imports): arg0 surface, arg1 stage (0 prepare, 1 apply), arg2 0 for GPU copy from client pages, else `reason | step<<8 | errno<<16` (reason: `wm-gpu-model/src/holds/miss.rs`; step, the failing import sub-step, and errno: `stilra_sys_dmabuf::shm_route`; older traces hold the bare reason), arg3 buffer bytes. `shm_routes` counts apply decisions. Prepare and apply may describe the same commit. `layout`, `pool-kind`, `shrink-seal`, `write-seal` and `pool-size` refuse by a check, without errno; older traces name all of these `populated`. `buffer_bytes` is the maximum buffer size. `recorded_shm_copy_bytes` sums independent SHM and prepared SHM writes from `commit-copy` across that surface, or null without evidence.

`pixel-lease-wait`: arg0 ns the loop waited for capture copies to release pixels it wanted to write, arg1 waits.

Optional events; absence leaves their evidence unavailable:

- `focus-change`: arg0 previous surface, arg1 new surface, arg2 cause (0 keyboard, 1 pointer, 2 other)
- `window-grab`: span: arg0 window id, arg1 mode (0 move, 1 resize), arg2 surface; covers drag
- `commit-copy`: span: arg0 surface, arg1 bytes written to retained copy/staging after row-diff/commit merging (packed comparisons read changed rows again to copy them), arg2 declared damage px, arg3 path (0 shm, 1 dmabuf, 2 off-loop row copy, 3 shm held for frame GPU copy from client pages: arg1 0)

[Module identity](../../libs/support/trace/resources/src/modules.rs) is shared by CPU samples, heap dumps and WM memory snapshots. Heap and WM `modules` group mappings by path and load base, with `exec_base` when executable. CPU `maps` retain executable ranges and file offsets. Unreadable binaries remain mapped with no ELF build ID in the module row or CPU `build_ids`.
