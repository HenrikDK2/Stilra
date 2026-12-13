# CPU and RAM · Cycle 1 preflight

Base `303c0d169a54aacc85c8de7069f05d0af913042a`. No selected area, attempts, gains or failed rounds. The only shared entry at preflight was GOAL.md. Refresh the shared log and coordinate selection with the lead after profiling.

## Evidence and limits

`scripts/dev/dev just start` failed at line 32 with `nix: command not found`. The fallback at line 53 reported `exec: nix: cannot execute: Is a directory`. Neither just nor cargo was on PATH. The host exposed CPUs 0–4 with quota 400000/100000, a 16 GiB cgroup memory limit, readable /proc/self/smaps_rollup, taskset and strace. perf was absent. These observations describe the environment only. No product samples were collected.

## Ranked hypotheses pending attribution

| Priority | Candidate | Potential impact | Complexity | Confidence | First test |
|---|---|---|---|---|---|
| 1 | Eliminate obsolete idle service deadlines at their source | High if sustained across idle hours | Medium | Medium | Attribute idle wakes by PID and timer, compare active to quiescent transitions. Verify event delivery after reactivation. |
| 2 | Release retained per-window working sets after churn | High if post-close anonymous PSS grows | Medium | Medium | Repeat map, focus and close sequences. Compare per-mapping PSS after equal quiet periods against live heap bytes. Distinguish shared client pages and allocator fragmentation. |
| 3 | Reuse callback bookkeeping across frames | Medium if allocation or syscall cost is measurable | Low | Low | Count per-frame allocations and timer operations. Coordinate with latency specialist before reserving this area. Check callback order, destruction, throughput and tail latency. |

## Sources and implications

- [Linux proc documentation](https://docs.kernel.org/filesystems/proc.html) describes Pss_Anon, Pss_File and Pss_Shmem in smaps_rollup. Sample the rollup outside timed intervals and use smaps to identify mapping owners.
- [Powers et al., Mesh](https://arxiv.org/abs/1902.04738) shows how fragmentation can increase resident memory even after objects are freed. Compare live heap and page occupancy before attributing retained memory to a cache.
- [Sway output.c, pinned lines 94–191](https://github.com/swaywm/sway/blob/afc2d54e3cd3fac0b1bfa49b6fe797f8e34b56ee/sway/desktop/output.c#L94-L191) reuses a lazily created timer tied to buffer destruction, with immediate callback delivery when no delay applies. Check lifetime costs without changing Stilra pacing.

## Resume

After shell recovery and exclusive access, pin the approved CPU set and current integrated revision. Run `STILRA_BENCH_PROFILE=release scripts/dev/dev just bench-idle`, then `just bench` and `just bench-stress` under the same wrapper and profile. Save repeated control distributions and separate profiling runs. Compare service and WM CPU, wakes, PSS and retained memory with the team’s matched latency and rendering results. Select only a measured, unclaimed cost. Never treat missing telemetry as zero.
