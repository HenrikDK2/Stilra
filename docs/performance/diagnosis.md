# Diagnosis

`report.md` **At a glance**: ranked symptom, cost, culprit (process/surface/app/pid/exe), cause, entry points, fix direction. Then **Episodes**, **Missing evidence**. `report.json` → `diagnosis` (`findings`, `episodes`, `missing_evidence`, `stage_legend`). Code: `packages/wm/stilra-profile/src`.

- Entry points: [span source map](trace-contract.md#span-source-map); tested by [evaluation corpus](#evaluation-corpus).
- Rank: tier (3 deadline misses, 2 CPU, 1 waste/memory, 0 evidence quality), then main-thread ms. Episode replaces capture finding at ≥half its cost.
- Stages: `cpu` = main-thread self time (exclude children); `wait` = async, never CPU rules (`fence`, `syncobj-wait`, `repaint-wait`).
- Surface app_id/pid/process: `surface-owner`, `client-commit` arg1, resource samples (`exe` field for executable). Unresolved: `? #id`.

## Episode detection
Classify 0.5 s buckets; merge equal neighbors. Priority: `window-grab` (move/resize), `focus-change` or key/pointer delivery-surface change, pointer motion + held button (inferred drag), pointer motion, typing, steady single-surface commits (video/game), idle, compositor-only redraw, other client activity.

| Key | Value | Meaning |
| --- | --- | --- |
| `typing_keys_per_s` | 3 | key dispatches/s |
| `pointer_motion_per_s` | 8 | pointer dispatches/s |
| `cadence_min_hz` | 24 | min video/game commit Hz |
| `cadence_max_cv` | 0.35 | max commit-interval CV |
| `idle_commits_per_s` | 1 | quiet bucket idle below commits/s |
| `idle_frames_per_s` | 2 | quiet bucket redraw at or above frames/s |

Episode: main-thread CPU %, frames/s, commits/s, stage CPU/wait ms, top surfaces, process CPU % if sampled (2 s).

**Input and no-input seconds**: full second with evdev/fake-input wake = input (`spanmap.input_token`, `wm.wakeups.json` buckets); both → mixed input/idle. No-input row: wm user/kernel CPU % (sample intervals wholly in no-input seconds), wakes/s by source. Use this idle cost, not episode/process totals; flag missing CPU samples.

## Rules
Evaluate full capture and non-idle episodes ≥1 s.

| Rule | Fires when | Entry points |
| --- | --- | --- |
| `main-thread-copy` | surface commits ≥ `commit_min_count`, mean `client-commit` ≥ `commit_mean_ns`, core % ≥ `commit_min_core_percent` | `client-commit`, `surface-readback` for dma-buf |
| `full-damage` | surface whole-buffer damage share ≥ `full_damage_share`, buffer px ≥ `full_damage_min_px` | `surface-buffer-geometry` |
| `full-upload` | surface `surface-full-upload` share ≥ `upload_full_share` | `surface-full-upload` |
| `overdraw` | `frame-paint-area` painted/damaged px ≥ `overdraw_ratio` | `damage`, `upload` |
| `no-change-frames` | ≥ `no_change_frame_share` of ≥ `no_change_min_frames` frames repeat previous surface commits | `repaint-scheduled`, `compose` |
| `idle-wakeups` | 2 s idle episode loop wakes/s ≥ `idle_handlers_per_s`, or idle-gap process voluntary switches/s ≥ `idle_process_wakeups_per_s` | wake token source |
| `frame-callback-rate` | `frame-callbacks`/s ≥ `callback_over_refresh` × refresh | `frame-callbacks` |
| `commit-storm` | surface commits/s ≥ `storm_over_refresh` × refresh or total ≥ `storm_total_per_s` | `client-commit` |
| `duplicate-copy` | surface retains CPU image (sum `Surface pixel copy`, `Surface DMA-BUF fallback image`, `Surface parked unscaled pixels`, `Surface CPU reader copy`) and `Surface Vulkan texture`, each ≥ `duplicate_min_mib` MiB | `surface-full-upload` |
| `memory-growth` | process PSS growth ≥ `growth_min_mib` MiB and ≥ `growth_min_percent` % over ≥ `growth_min_seconds` s | none |
| `process-cpu` | sampled process (incl. rolling history) core % ≥ `process_cpu_core_percent` over ≥2 s; list five busiest | none |
| `profiler-overhead` | ring overwrite/drop, collector core % ≥ `collector_cpu_percent`, or retained events/s ≥ `events_per_s` | none |
| `compose-cost` | compose self core % ≥ `compose_min_core_percent`; name dominant stage span | the stage span |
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

Thresholds: change code/docs together (enforced).

## Missing evidence
Name missing flag/event: empty `samples.jsonl` → `stilra-profile record`; missing `exe`, `focus-change`, `window-grab`, `frame-paint-area`, `commit-copy` → check build/[span map](trace-contract.md#span-source-map); stacks → `record --perf`; overwrite → `STILRA_PROFILE_RING_MIB`; incomplete frame coverage.

## Evaluation corpus
`packages/wm/stilra-profile/src/evaluate/{corpus,cases}.rs` (`cargo test -p stilra-profile evaluate` checks span map against Rust/docs): synthetic capture per defect, real trace names/args. Top finding must match rule/entry/culprit surface; `fence-wait` (async only), `clean-typing` yield none. New rule/fix needs case; use live capture for client-reproduced defects.
