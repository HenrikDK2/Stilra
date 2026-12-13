# Cycle 1 CPU and RAM evidence proposal

## Establish eligibility

Run the standard release `stress.py` from the specialist worktree under the shared lock. After the lead verifies the run event, invoke `python3 /workspace/scratch/cpu-report.py <run-folder>`. The original file is `<out>/*/stress.md`, copied to `<run-folder>/stress.md`. Record the SHA-256, revision, fixture mode, CPU affinity, workload and app versions. Require the same ordered phases, active client counts, work completed, trace completeness, no missing cells and no warnings. Never substitute zero or selectively drop a pair. An incomplete series cannot clear a gate.

`tools/bench/src/stress/phase.rs` includes profiling. CPU seconds use summed live-thread schedstat deltas. Exited threads can disappear from the total. Confirm stable thread membership or use a cumulative counter covering exits in a separate, unprofiled focused benchmark. PSS is one end-of-phase smaps_rollup sample. Compare matched recovery intervals after the same churn. The two-second idle phase is diagnostic only. Attribute retained allocations and shared mappings separately. CPU values round to 0.01 s and PSS to 0.1 MiB. Never pool different phases or treat endpoint PSS as peak memory.

## Freeze before editing

Select one primary metric and one fixed-workload phase before testing. Use CPU seconds for equal work, core percentage points for fixed-time idle, or MiB for retained PSS. Establish twelve matched A/A control pairs on the same host, then twelve independent A/B pairs in alternating AB, BA order with fresh sessions. Use the same frozen profile, rendering, warm-up, affinity, input traces and collection procedure. Use an isolated, unprofiled focused workload for inference. Recheck with full stress reports. If the time limit prevents twelve pairs, report insufficient evidence and keep the original limit.

Compute differences as baseline minus candidate in native units. Freeze noise as the nearest-rank 95th percentile of absolute A/A differences, the maximum for twelve pairs. Proposed minimum gains are max(0.02 CPU s, 2% of median control CPU), 0.2 idle core percentage points, and max(1 MiB, 1% of median control PSS). The gain threshold is the larger of measured noise and the practical minimum. Freeze allowable regressions at the practical minima alone. A noisy host never expands that allowance.

Sort the twelve paired differences. Use the median and the third through tenth values inclusive for a distribution-free two-sided interval on the population median. Coverage under independent continuous pairs is 1 − 2 × (1 + 12 + 66) / 4096 = 96.14%, conservative for a 95% requirement. Require the lower bound above the gain threshold and both order groups’ medians positive. For each secondary metric require the lower bound above the negative allowed regression. Resolve drift or order effects before acceptance. Require fresh independent reproduction on the integrated revision and all other metric and correctness gates. Preserve mean, nearest-rank P95/P99, maximum, sample count and raw values per arm. At twelve observations both tail estimates equal the maximum.

## Synthetic example only

Control CPU median 1.00 s, maximum absolute A/A difference 0.03 s. Threshold 0.03 s. Sorted A/B savings in seconds [0.01, 0.03, 0.04, 0.04, 0.05, 0.05, 0.05, 0.06, 0.06, 0.07, 0.08, 0.09] have median 0.05 and interval [0.04, 0.07], clearing the primary bound. At 120 MiB control PSS the allowed regression is 1.2 MiB. Sorted PSS savings [−2, −1.8, −1.4, −1, −0.8, −0.5, 0, 0, 0.2, 0.3, 0.4, 0.5] have lower bound −1.4 MiB, so reject acceptance. These examples contain no Stilra measurements.

## SHM proxy limitations

Positional reads retain one extra descriptor per eligible live Mapping. The descriptor table, file references and mapping residency differ from the production path. Count descriptors by file identity and mapping lifecycle in a separate attribution pass. Compare equal fixture modes and equal live pools, then reproduce native A/B results on a host supporting process_vm. Never subtract estimated overhead, extrapolate native PSS, or qualify descriptor, SHM, import, RAM or latency changes from the proxy alone. Avoiding the extra descriptor would require reusing an existing owned handle with a guaranteed lifetime, such as a pool-owned shared File, across all copy APIs. A raw fd or reopened pathname cannot safely substitute.

## Disk atlas diagnostic

From the repository, run `python3 <path-to>/atlas-check.py bench-fast` after building the WM, wm-bench and launcher with their test switches. The probe acquires the lead's shared lock, exits 75 if busy, and starts a private headless compositor through the Nix wrapper. It tests a 1200×900 scale-2 shadowed terminal on a 5120×1440 output at scale 1.15. Closing its neighboring client changes its geometry. A hash comparison covers both complete SHM slots, including padding, before and after the resize. It also checks the sandbox marker and unlinked atlas descriptor.

The bench-fast probe showed a change from 23,577,600 to 94,310,400 atlas bytes and from 47,155,200 to 94,310,400 SHM bytes. Both slot hashes matched across storage modes at both sizes. This verifies bytes for one configuration sequence only. A 65-client extrapolation of the larger atlas alone is 5.71 GiB on disk, excluding temporary overlap while replacing old files and any larger atlas dimensions. The two SHM slots remain memory-backed. Actual geometry varies by client and resize history.

A fresh or enlarged atlas incurs one additional file creation and full write. A buffer rebuild reads its configured rows, including stride padding, into a newly zeroed vector. Reuse at an unchanged size avoids this work. Animated clients keep resident atlases. Disk paging, cache pollution, file writeback and cgroup reclaim can still affect other phases, scheduler time and apparent client PSS. Record disk availability, cgroup memory.events deltas, anonymous memory, file cache and shmem separately. Compare the same fixture mode across both arms and require native confirmation. Do not rank the fixture itself as a product improvement.
