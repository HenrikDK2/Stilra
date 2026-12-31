# Profiler diagnosis

`report.md` **At a glance** contains ranked symptoms, cost, culprit (process/surface/app/pid/exe), cause, entry points and fix direction. **Episodes** partitions activity; **Missing evidence** records coverage gaps. JSON: `report.json` → `diagnosis` (`findings`, `episodes`, `missing_evidence`, `stage_legend`).

- Entry points: [span source map](trace.md#span-source-map); tested by [evaluation corpus](#evaluation-corpus).
- Rank: tier (3 deadline misses, 2 CPU, 1 waste/memory, 0 evidence quality), then main-thread elapsed ms. Episode replaces capture finding at ≥half its cost.
- Surface app_id/pid/process: `surface-owner`, `client-commit` arg1, resource samples (`exe` field for executable). Unresolved: `? #id`.

## Finding expensive paths

Rebuild with `stilra-profile report DIR_OR_ZIP`. Read **WM main-thread hotspots** even when no rule fires. Follow a mapped entry and inspect the peak start in the trace. Check ring loss and resource samples before inferring CPU demand.

`diagnosis.hotspots` ranks up to eight retained paths each for work, waits and surface commit/upload observations by elapsed self nanoseconds. Surface rows overlap work. Labels use the capture’s surface lookup. The event-handler thread ID with most handler observations identifies the main thread. Absent handlers leave attribution unavailable.

`capture` and `phases` share counts and peak timestamps. Phase windows need observed stress boundaries, matching WM identity and monotonic clock, chronological order and capture containment. Spans belong to the window where they start, including any elapsed time beyond its end. Handler counts measure dispatches. Visibility, physical latency and per-thread scheduler CPU remain unknown.

After each optimization, ask investigators which costs were hard to locate and which labels or missing measurements misled them. Recheck revised reports against their original evidence and ask them to verify the attribution.

## Wake source identity

Check `idle_budget.wakeups` for component, PID, raw token and registered name. Wakeup files explicitly label idle timeouts. Numeric token zero can identify a real source. In CPU samples zero also encodes missing dispatch, and timer sites use zero for unwatched timers. Neither can establish attribution to slot zero.

CPU samples borrow names from a unique wakeup file matching component and PID. Multiple runtimes in one process can reuse a slot. The first registered name wins. An unnamed service token alone cannot identify a window or service, even when its high bits match another token.

## Time attribution

Current [span accounting](../../packages/stilra-wm/profile-frames/src/diag_stats/stats.rs) computes self-time as elapsed duration minus nested same-thread spans, floored at zero. Windows select span starts; durations remain untrimmed. `cpu` classifies main-thread work; blocking/descheduling remains included. `wait` spans (`fence`, `syncobj-wait`, `repaint-wait`) are excluded from CPU rules. **Scheduler CPU attribution remains unresolved** ([recorded limitation](../development/profiling.md#interpretation)). Existing field names and thresholds describe the implementation, not measured scheduler CPU:

| Field/rule | Current calculation |
| --- | --- |
| `cpu_ms_by_stage`, `cpu_ms` | Main-thread `cpu` elapsed self-time, by stage/total |
| `wait_ms_by_stage`, `wait_ms` | Main-thread `wait` elapsed self-time, by stage/total |
| `main_thread_cpu_percent` | 100 × full main-thread `event-handler` ns / (1e9 × window seconds) |
| `top_surfaces[].cpu_percent`, `main-thread-copy` core % | 100 × full `client-commit` ns / (1e9 × window seconds) |
| `compose-cost` `core_percent`, `cpu_ms_by_span` | 100 × compose-stage `cpu` self ns / (1e9 × window seconds); self ms by span |

Process CPU comes separately from sampled counters.

## Episode detection

Key, pointer and button dispatches include current spans and legacy markers. Sparse pointer activity also excludes idle. The detector classifies 0.5 s buckets and merges equal neighbors. Priority: `window-grab` (move/resize), `focus-change` or key/pointer delivery-surface change, pointer motion + held button (inferred drag), pointer motion, typing, steady single-surface commits (video/game), idle, compositor-only redraw, other client activity. `events not analysed` covers time before the newest events the report keeps; no rule runs on it.

| Key | Value | Meaning |
| --- | --- | --- |
| `typing_keys_per_s` | 3 | key dispatches/s |
| `pointer_motion_per_s` | 8 | pointer dispatches/s |
| `cadence_min_hz` | 24 | min video/game commit Hz |
| `cadence_max_cv` | 0.35 | max commit-interval CV |
| `idle_commits_per_s` | 1 | quiet bucket idle below commits/s |
| `idle_frames_per_s` | 2 | quiet bucket redraw at or above frames/s |

Episodes include the [time fields](#time-attribution), frames/s, commits/s, top surfaces and process CPU % if sampled (2 s).

## Rules

Rules evaluate the full capture and non-idle episodes ≥1 s. Each threshold is written as `name` value.

| Rule | Fires when | Entry points |
| --- | --- | --- |
| `main-thread-copy` | surface commits ≥ `commit_min_count` 20, mean `client-commit` ≥ `commit_mean_ns` 500000, elapsed core % ≥ `commit_min_core_percent` 2.0 | `client-commit`, `surface-readback` for dma-buf |
| `full-damage` | surface whole-buffer damage share ≥ `full_damage_share` 0.9, buffer px ≥ `full_damage_min_px` 1000000 | `surface-buffer-geometry` |
| `full-upload` | surface `surface-full-upload` share ≥ `upload_full_share` 0.5 | `surface-full-upload` |
| `overdraw` | `frame-paint-area` painted/damaged px ≥ `overdraw_ratio` 4.0 | `damage`, `upload` |
| `no-change-frames` | ≥ `no_change_frame_share` 0.25 of ≥ `no_change_min_frames` 30 frames repeat previous surface commits | `repaint-scheduled`, `compose` |
| `idle-wakeups` | 2 s idle episode loop wakes/s ≥ `idle_handlers_per_s` 4.0, or idle-gap process voluntary switches/s ≥ `idle_process_wakeups_per_s` 20.0 | wake token source |
| `frame-callback-rate` | `frame-callbacks`/s ≥ `callback_over_refresh` 1.25 × refresh | `frame-callbacks` |
| `commit-storm` | surface commits/s ≥ `storm_over_refresh` 1.5 × refresh or total ≥ `storm_total_per_s` 400 | `client-commit` |
| `duplicate-copy` | independent per-process-generation CPU category peaks (sum `Surface pixel copy`, `Surface DMA-BUF fallback image`, `Surface parked unscaled pixels`, `Surface CPU reader copy`, `Surface HDR native image`) and `Surface Vulkan texture` peak each ≥ `duplicate_min_mib` 4.0 MiB. Check peak geometry, timing and scaling before inferring duplication | `surface-full-upload` |
| `memory-growth` | process PSS growth ≥ `growth_min_mib` 32.0 MiB and ≥ `growth_min_percent` 20.0 % over ≥ `growth_min_seconds` 10.0 s | none |
| `process-cpu` | sampled process (incl. rolling history) core % ≥ `process_cpu_core_percent` 10.0 over ≥2 s; five busiest included | none |
| `profiler-overhead` | ring overwrite/drop, collector core % ≥ `collector_cpu_percent` 1.0, or retained events/s ≥ `events_per_s` 50000 | none |
| `compose-cost` | compose elapsed self core % ≥ `compose_min_core_percent` 8.0; dominant stage span named | the stage span |
| `deadline` | existing frame-miss findings (`compose_over_budget`, `repaint_timer_late`, `fence`, `scanout`) | cause span |

## Reading incomplete evidence

Rebuilds serialize writers and retain prior report files for rollback on a reported failure. Readers can see updates in progress. A crash or failed recovery may require another rebuild. Inspect segment loss alongside ring drops and overwrites. Missing trace arrays and unreadable trace inputs fail the merge.

An input with an ambiguous dispatch timestamp cannot establish a unique response. Launch requests consume matching launcher surfaces once. Frame membership indicates output overlap. A frame's late flag tests its planned target, while aggregate misses count vblanks with pending content and use sequence gaps when targets are unavailable.

Phase coverage requires compatible checkpoint identities. Missing mappings, CPU counters and invalid deltas stay unknown. `basis_conflicts` counts owner keys with multiple measurement bases. A changed basis cannot establish retained growth from an absent endpoint.

`idle_budget.cpu[].inclusive` ranks the top 20 frames by sampled stacks containing them. Each distinct function, file and line counts once per stack. Counts overlap. Compare self samples to distinguish leaf costs from frequent callers. Missing samples cannot establish inactivity.

`idle_motion.dispatch_delivery` matches a unique motion dispatch (send requested) to its first recorded `pointer-delivery` marker by PID, thread and exact dispatch timestamp in arg3. Nearest-rank percentiles measure elapsed time to the WM send marker, including coalescing. Missing or ambiguous matches stay outside the distribution. Client receipt and presentation require separate evidence.

`work_costs["surface backing"]` reports the largest observed sum of main and parked logical bytes in one `surface-storage` event per surface, map generation and storage type. Read the two components at that event. Separate component peaks can occur at different times. Physical residency remains unknown.

Session queued bytes include blocks being written at the status read. The flush threshold does not measure allocated RAM. A dispatch without damage or a work marker can still deliver input.

`idle_budget.wakeups[].timer_sites` ranks programming attempts by site, including disarms and sites without observed wakes. Inspect matching dispatch counters separately. Missing handler timing stays unavailable.

Check the recorded binary before interpreting stack names. A replacement at the same path can produce plausible unrelated symbols. Sampled heap sites describe live allocations only. Untagged samples may resolve to callers even when the subsystem is unknown.

Repeated surface commit metadata does not establish visible repetition, even on headless outputs. Check animation, cursor and presentation evidence.

## Copy evidence

`work_costs.commit_copies` groups `commit-copy` by surface ID and route. Compare declared damage pixels with recorded bytes written after merging and row comparison. Prepared SHM observations count uses at commit. A held GPU route with zero copied bytes says nothing about device traffic.

`work_costs.shm_requests` groups `shm-rows` by backend, row width, stride and row count across recency flags. Requested bytes exclude padding. Changed rows include only measured comparisons. CPU and elapsed totals have independent observation counts. Markdown lists up to 32 groups per section. JSON keeps all groups and original recency breakdowns.

Row events lack surface and job identifiers. Do not infer discarded jobs, direct versus scratch comparison, imported host page spans or rebindings from similar sizes.

`sample_status` on heap reports distinguishes observed live samples, zero live samples, a disabled sampler and unknown coverage. Zero sampled bytes cannot establish zero allocations.

## Gauges

`gauges` in `report.json` derives from `samples.jsonl` per Stilra process: wakeups/s (context switches of threads alive at both ends), CPU, RSS, PSS, RSS slope, minor and major faults/s, written bytes/hour and write syscalls/s. `idle` covers the longest period without a frame, with poll sources and timer arms per component; `all` covers the capture. `score` adds 1% of a core, 100 MiB PSS, 50 wakeups/s, 10 MiB/h written and 0.1 MiB/min growth, one point each. `cache` is the growth of `~/.cache/stilra`. `client` reports composed frames/s, commits/s per surface, direct-scanout hit rate and copies per frame; cadence counts intervals between distinct frame stamps. Scanout uses the frame's `direct_scanout` flag, falling back to legacy surface flags. Copies use surface `copies`. Both stay null without observations. `/proc/PID/io` has no fsync counter. The idle stress phase holds a static screen 8 s; stress-batch vetoes on idle wakeups, RSS growth, writes and score.

## Missing evidence

Coverage includes resource samples (`samples.jsonl`), `exe`, `focus-change`, `window-grab`, `frame-paint-area`, `commit-copy`, optional stacks, ring loss and frame completeness. Stack capture uses `--perf`; ring capacity uses `STILRA_PROFILE_RING_MIB`.

## Evaluation corpus

`packages/stilra-wm/profile/src/evaluate/{corpus,cases}.rs` constructs synthetic captures with production trace names/args. Assertions cover rule/entry/culprit surface; `fence-wait` (async only) and `clean-typing` yield none. The test runner schedules each case independently. Threshold and span-map checks validate the reference against source. Emitter checks ignore quoted examples, comments and test fixtures.
