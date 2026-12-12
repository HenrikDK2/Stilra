# Diagnosis

`report.md` **At a glance** ranks findings: symptom, numbers, culprit (process/surface/app/pid/exe), root-cause class, code entry points, fix direction. Then **Episodes**, **Missing evidence**. Same in `report.json` → `diagnosis` (`findings`, `episodes`, `missing_evidence`, `stage_legend`). Code: `packages/wm/stilra-profile/src`.

- Entry points: [span source map](trace-contract.md#span-source-map). `cargo test -p stilra-profile evaluate` checks map against Rust/this page, runs defect corpus.
- Rank: tier (3 deadline misses, 2 CPU cost, 1 waste/memory, 0 measurement quality), then main-thread ms. Episode finding replaces whole-capture finding at ≥half its cost.
- Stages: `cpu` (main-thread self time, subtract children), `wait` (`fence`, `syncobj-wait`, `repaint-wait`: async, not CPU). Never feed waits to CPU rules.
- Resolve surface app_id/pid/process from `surface-owner`, `client-commit` arg1, resource samples. `exe` needs sample `exe` field. Unresolved: `? #id`.

## Episode detection
Classify half-second buckets; merge adjacent equal labels. Priority: `window-grab` (move/resize), `focus-change` or keyboard/pointer delivery-surface change (focus switching), pointer motion with button held (inferred drag), pointer motion, typing, one steady-commit surface (video/game), idle, compositor-only redraw, other client activity. Thresholds:

| Key | Value | Meaning |
| --- | --- | --- |
| `typing_keys_per_s` | 3 | key dispatches per second for typing |
| `pointer_motion_per_s` | 8 | pointer dispatches per second for motion |
| `cadence_min_hz` | 24 | lowest commit rate counted as video/game cadence |
| `cadence_max_cv` | 0.35 | largest commit-interval variation for cadence |
| `idle_commits_per_s` | 1 | commits per second below which a quiet bucket is idle |
| `idle_frames_per_s` | 2 | frames per second at or above which a quiet bucket is compositor-only redraw |

Episode: main-thread CPU %, frames/s, commits/s, CPU/wait ms by stage, top surfaces, per-process CPU % if sampled (2 s resolution).

**Input and no-input seconds** after At a glance: input second = full second with evdev/fake-input wake (`spanmap.input_token`, per-second buckets in `wm.wakeups.json`). Both kinds → mixed input/idle. No-input row: wm user/kernel CPU % (sample intervals wholly within no-input seconds), wakes/s by source for those seconds only. Judge idle cost here, not episode/process totals. Mark missing CPU samples.

## Rules
Run every rule on full capture and each non-idle episode ≥1 s.

| Rule | Fires when | Entry points |
| --- | --- | --- |
| `main-thread-copy` | a surface has `commit_min_count` commits, mean `client-commit` span at least `commit_mean_ns` and at least `commit_min_core_percent` of a core | `client-commit`, `surface-readback` for dma-buf |
| `full-damage` | at least `full_damage_share` of a surface's commits damage its whole buffer, buffer at least `full_damage_min_px` | `surface-buffer-geometry` |
| `full-upload` | at least `upload_full_share` of a surface's uploads are `surface-full-upload` | `surface-full-upload` |
| `overdraw` | `frame-paint-area` painted/damaged pixels at least `overdraw_ratio` | `damage`, `upload` |
| `no-change-frames` | at least `no_change_frame_share` of at least `no_change_min_frames` frames list the same surface commits as the frame before | `repaint-scheduled`, `compose` |
| `idle-wakeups` | an idle episode of 2 s wakes the main loop at least `idle_handlers_per_s`, or an idle-gap process reaches `idle_process_wakeups_per_s` voluntary switches | wake token source |
| `frame-callback-rate` | `frame-callbacks` per second reaches `callback_over_refresh` times refresh | `frame-callbacks` |
| `commit-storm` | a surface commits at `storm_over_refresh` times refresh, or all surfaces reach `storm_total_per_s` | `client-commit` |
| `duplicate-copy` | a surface retains a CPU image (`Surface pixel copy`, `Surface DMA-BUF fallback image`, `Surface parked unscaled pixels` or `Surface CPU reader copy`, summed) and `Surface Vulkan texture`, both at least `duplicate_min_mib` MiB | `surface-full-upload` |
| `memory-growth` | process PSS grows `growth_min_mib` MiB and `growth_min_percent` % over `growth_min_seconds` s | none |
| `process-cpu` | a process in the resource samples (rolling history included) uses `process_cpu_core_percent` % of a core over at least 2 s; the symptom lists the five busiest | none |
| `profiler-overhead` | ring overwrote or dropped events, collector at `collector_cpu_percent` % of a core, or `events_per_s` retained events/s | none |
| `compose-cost` | compose self time reaches `compose_min_core_percent` % of a core; names the dominant stage span | the stage span |
| `deadline` | existing frame-miss findings (`compose_over_budget`, `repaint_timer_late`, `fence`, `scanout`) | cause span |

| Key | Value |
| --- | --- |
| `commit_min_count` | 20 |
| `commit_mean_ns` | 500000 |
| `commit_min_core_percent` | 2.0 |
| `full_damage_share` | 0.9 |
| `full_damage_min_px` | 1000000 |
| `upload_full_share` | 0.5 |
| `overdraw_ratio` | 4.0 |
| `no_change_frame_share` | 0.25 |
| `no_change_min_frames` | 30 |
| `callback_over_refresh` | 1.25 |
| `storm_over_refresh` | 1.5 |
| `storm_total_per_s` | 400 |
| `compose_min_core_percent` | 8.0 |
| `idle_handlers_per_s` | 4.0 |
| `idle_process_wakeups_per_s` | 20.0 |
| `duplicate_min_mib` | 4.0 |
| `process_cpu_core_percent` | 10.0 |
| `growth_min_mib` | 32.0 |
| `growth_min_percent` | 20.0 |
| `growth_min_seconds` | 10.0 |
| `collector_cpu_percent` | 1.0 |
| `events_per_s` | 50000 |

Thresholds are starting points; change code/docs together (enforced).

## Missing evidence
Name missing flag/event: empty `samples.jsonl` → `stilra-profile record`; absent `exe`, `focus-change`, `window-grab`, `frame-paint-area`, `commit-copy` (older wm builds; span source map); stacks → `record --perf`; overwrite → `STILRA_PROFILE_RING_MIB`; incomplete frame coverage.

## Evaluation corpus
`packages/wm/stilra-profile/src/evaluate/{corpus,cases}.rs` (`cargo test -p stilra-profile evaluate`): synthetic capture per injected defect, real trace names/args. Top finding must match rule, entry point, culprit surface; `fence-wait` (async only) and `clean-typing` yield none. New rule/fix needs case; replace with live-session capture when a client reproduces defect.
