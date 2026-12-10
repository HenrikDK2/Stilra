# Performance

- [Usage profile](usage-profile.md); [research](../research/performance-rationale.md) is lookup only.
- Optimize latency, cadence, throughput, memory and energy; preserve behavior, security and quality. Never hide load with arbitrary sleeps, delayed input, skipped checks or dropped required work.

### Architecture

- No syscall per loop turn for bookkeeping: publish liveness/stall state in an atomic and let one coarse background check read it.
- Own authoritative state once; update derived state incrementally when inputs change.
- Schedule from presentation feedback; park between events/deadlines and disarm completed timers. No idle redraws or wakeups without pending work.
- Keep input/render paths nonblocking. Bound queued/running work and payload bytes; handle overload without blocking input. Cancel obsolete work safely; check input generations before applying results. Preserve event order, protocol semantics and client progress.
- Give requests that stage nothing a fast path decided from an explicit "state staged" mark set by every staging request; prove mark completeness by a test over all handlers and compare fast and full paths in test runs.

### Rendering

- Skip invisible/unchanged painting, not required commits, captures, callbacks or buffer releases. Coalesce only replaceable updates.
- Separate scene and target damage; track old/new bounds, effect dependencies and target-buffer history. Use committed surface/buffer transforms; repaint fully when validity is unknown or cheaper.
- Keep data resident; use supported acceleration/direct presentation with fallback. Replace broad waits only with correct completion tracking; never remove required synchronization.
- Keep one copy of client pixels: when a GPU texture exists, commits go straight to upload staging and pixel readers read the texture back on demand; never assume a CPU copy exists.
- Batch compatible operations and reuse valid intermediates without delaying presentation.

### Resources

- Define owners, complete cache keys, invalidation, bounds and eviction before adding caches/pools; release obsolete resources after final use. Balance reuse/recreation cost against memory pressure.
- Pages of another process's memory read through a mapping count in the reader's RSS: keep them mapped while reads continue, unmap them after a quiet period timed from the last read, never per read.
- If allocation/copying is hot, reuse bounded buffers and improve data locality. Avoid oversized preallocation or repeated shrink/regrow; distinguish retained capacity from leaks.
- Event-loop turns and callback-only client cycles allocate nothing and make no syscalls beyond the wake, the client read/write and the vblank request; gate syscalls and allocations per cycle, counting only what the protocol library itself adds as the floor.

### Measurement

- Repeat isolated, pinned baseline/candidate runs with equivalent optimized builds, renderer, workload, settings and instrumentation; report variance.
- Test affected scenarios: sustained idle, focus changes, window movement, and cold/warm/sustained workloads. Measure relevant CPU, memory including PSS, GPU, wakeups, frame misses and p50/p99 input-to-presentation latency; label unavailable metrics and proxies.
- Bench clients must carry the properties a fast path tests: pixel format and alpha, real change versus claimed damage, visibility, buffer scale. A path proven only with opaque, fully changing buffers is unproven for real applications.
- Build profile: iterate with `bench-fast` (no LTO, within about 5% of release wm CPU); take reported and gate numbers with `STILRA_BENCH_PROFILE=release`, never mixing profiles in one comparison. See [build profile](../workflow/verification.md#build-profile).
- Use consistent clocks and actual presentation feedback; CPU submission time is not GPU completion. Account for profiler overhead. Software-rendered results do not prove physical-GPU gains.

### Workflow

- Follow the [investigation procedure](investigation.md). Identify the dominant measured cost and state a testable hypothesis before editing. Remove redundant work and improve algorithms/data layout before specialization or parallelism; reuse existing mechanisms.
- Before designing an optimization, research the area online (web search: vendor and API docs, papers, maintainer write-ups, current best practice) and read how comparable projects implement it (wm: wlroots, sway, KWin, Hyprland, Mutter, Smithay) at a pinned commit. Aim for the best achievable result, not the first fix that helps: pick the best fit for the measured cost; report source URLs and why candidates were rejected.
- Make attributable changes; test correctness, transitions and fallbacks. Claim gains only with repeatable evidence and acceptable latency/memory tradeoffs; report uncertainty, commands, revisions and conditions.
