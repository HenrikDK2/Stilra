# Cloud stress memory capacity review

Run source `/workspace/scratch/stress-memory.jsonl` (145 complete samples over 436.40 s, 135 with WM, final record True). Samples are lower bounds on actual peaks. Whole-cgroup totals include other processes.

## Observed peaks

| Measure | Peak | Elapsed s |
|---|---:|---:|
| Cgroup current | 17,178,820,608 bytes | 363.73 |
| Cgroup anon | 6,296,760,320 bytes | 363.73 |
| Cgroup kernel | 530,325,504 bytes | 233.42 |
| Cgroup file | 11,025,817,600 bytes | 257.72 |
| Cgroup shmem | 3,711,885,312 bytes | 327.41 |
| Cgroup file_dirty | 1,610,752,000 bytes | 27.05 |
| Cgroup file_writeback | 120,266,752 bytes | 30.07 |
| Cgroup simultaneous anon + kernel + shmem | 10,183,110,656 bytes | 363.73 |
| wm anonymous RSS | 753,396 KiB | 96.40 |
| wm-bench anonymous RSS | 4,792,736 KiB | 169.07 |
| stilra-bench anonymous RSS | 369,564 KiB | 400.11 |
| files anonymous RSS | 54,520 KiB | 403.16 |
| foot anonymous RSS | 45,040 KiB | 400.11 |
| .firefox-wrappe anonymous RSS | 567,944 KiB | 60.19 |
| Largest single wm-bench anonymous RSS | 310,308 KiB | 294.07 |
| wm-bench group | 89 processes | 400.11 |

Cgroup limit 17,179,869,184 bytes. File includes shmem. Anonymous RSS is not PSS. wm-bench includes helpers, and the Firefox wrapper count excludes browser subprocesses. Skipped process reads during WM samples total 48. WM samples with incomplete wm-bench RSS count total 1. Sampler CPU 4.283 s. No per-process CPU counters in this memory stream.

## Memory events

- max 122393 → 125105 (+2712)
- oom 15 → 15 (+0)
- oom_kill 12 → 12 (+0)
- oom_group_kill 0 → 0 (+0)

## Qualification

The recorded command targets 100 windows on five workspaces at 5120×1440, scale 1.15. Memory samples cannot establish window placement, trace coverage or native performance. Cgroup file and dirty counters do not measure disk allocation.

### Capture 20261213T010045Z-v5337lau

- Sources under `/workspace/Stilra/.target/stress/disk-check` plus `.target/logs/bench-stress.log` and `/workspace/scratch/disk-stress.log`.
- Sampled cgroup usage came within 1 MiB of the 16 GiB limit. Limit events increased without new OOM kills. No disk usage time series was recorded. The retained capture occupies 164,347,904 bytes on disk (`du -s -B1`), excluding transient atlas files. This is insufficient to establish peak storage demand.
- In `samples.jsonl`, 121 snapshots give 120 adjacent intervals. With CLK_TCK=100, sum differences of utime+stime for matching name/PID/start pairs across each interval and divide by elapsed seconds to obtain percent of one core. WM peak 82.92% (166 ticks over 2605890195789–2607892034110 ns), pooled wm-bench peak 92.47% (182 ticks over 2515924249160–2517892544353 ns). This excludes unmatched short-lived clients. These are sampled averages, not instantaneous maxima. The unpatched `stress.md` also reports 84.7% WM core for Super+W and 57.34 CPU seconds over 201.03 seconds of actions. That phase accounting can lose exited threads.
- WM and frame coverage are complete per `collector.evidence.json`. Panel lost 62 trace entries, all four Files traces are partial, perf unavailable. Cursor, focus and workspace trials show complete coverage, but 11 windows were unconfirmed at startup and 45 fillers had unconfirmed workspace placement.
- Desktop completed 59/59 bindings and 23 mapped roles. The full command exited 1 after 408.1 seconds. `firefox-focus.md` reports no settled headless dump of adjacent Firefox and Task Manager tiles.
- **Open.** No new OOM kills in this run. Full command success, complete placement and trace coverage, peak disk usage and independent native comparisons remain absent. Do not qualify any gain from this capture.
