# Diagnosis

`report.md` opens with **At a glance**: ranked findings, each with symptom, numbers, culprit (process, surface, app, pid, exe), root-cause class, code entry points and fix direction. **Episodes** and **Missing evidence** follow. `report.json` carries the same under `diagnosis` (`findings`, `episodes`, `missing_evidence`, `stage_legend`). Code lives in `the stilra-profile crate (`packages/wm/stilra-profile/src`)`.

- Entry points come from the span source map in [trace-contract](trace-contract.md#span-source-map). `cargo test -p stilra-profile evaluate` checks the map against Rust source and this page, then runs the defect corpus.
- Rank: tier (3 deadline misses, 2 CPU cost, 1 waste or memory, 0 measurement quality), then cost in main-thread ms. An episode-scoped finding replaces the whole-capture one when it holds at least half its cost.
- Stages are labelled `cpu` (main-thread self time, children subtracted) or `wait` (`fence`, `syncobj-wait`, `repaint-wait`: asynchronous, not CPU). Wait time never feeds a CPU rule.
- Surfaces resolve to app_id, pid and process from `surface-owner`, `client-commit` arg1 and resource samples; `exe` needs the `exe` field in resource samples. Unresolved surfaces print as `? #id`.

## Episode detection
Half-second buckets are classified, then adjacent equal labels merge. Priority: `window-grab` span (move or resize), `focus-change` event or a keyboard/pointer delivery-surface change (focus switching, keyboard or pointer), pointer motion with a button held (inferred drag), pointer motion, typing, one surface committing at a steady cadence (video/game), idle, compositor-only redraw, other client activity. Thresholds:

| Key | Value | Meaning |
| --- | --- | --- |
| `typing_keys_per_s` | 3 | key dispatches per second for typing |
| `pointer_motion_per_s` | 8 | pointer dispatches per second for motion |
| `cadence_min_hz` | 24 | lowest commit rate counted as video/game cadence |
| `cadence_max_cv` | 0.35 | largest commit-interval variation for cadence |
| `idle_commits_per_s` | 1 | commits per second below which a quiet bucket is idle |
| `idle_frames_per_s` | 2 | frames per second at or above which a quiet bucket is compositor-only redraw |

Each episode lists main-thread CPU %, frames/s, commits/s, CPU and wait ms by stage, top surfaces and, when resource samples exist, CPU % per process (2 s sample resolution).

**Input and no-input seconds** follows At a glance: a full second is an input second when the wm loop woke for an evdev or fake-input token (`spanmap.input_token`, per-second buckets of `wm.wakeups.json`). A capture with both kinds says it mixes input and idle; the no-input row gives wm CPU (user and kernel %, from resource-sample intervals wholly inside no-input seconds) and loop wakes/s by source for those seconds only. Judge idle cost from that row, not from episode or process totals. Without resource samples the CPU part says so.

## Rules
Every rule runs on the whole capture and on each non-idle episode of at least 1 s.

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

Thresholds are starting points; change a value in code and here together, the check enforces both.

## Missing evidence
Each unknown names the flag or event that provides it: empty `samples.jsonl` (use `stilra-profile record`), absent `exe`, `focus-change`, `window-grab`, `frame-paint-area`, `commit-copy` events (absent from older wm builds; see the span source map), `record --perf` stacks, `STILRA_PROFILE_RING_MIB` after ring overwrite, incomplete frame coverage.

## Evaluation corpus
`packages/wm/stilra-profile/src/evaluate/{corpus,cases}.rs` (run by `cargo test -p stilra-profile evaluate`) synthesize captures with one injected defect each, using the real trace names and argument layouts. The top finding must carry the expected rule, entry point and culprit surface; `fence-wait` (async wait only) and `clean-typing` must yield none. Add a case with every new rule or diagnosis fix; replace a case with a live-session capture when a client can reproduce the defect.
