# Performance

- [Usage profile](usage-profile.md).
- Improve latency, cadence, throughput, memory, energy without changing behavior/security/quality. No sleeps, delayed input, skipped checks or dropped required work to hide load.

### Architecture

- No per-turn bookkeeping syscall: atomic liveness/stall state, coarse background check.
- One authoritative state; update derived state incrementally as inputs change.
- Schedule from presentation feedback; wait for events/deadlines, stop finished timers. No idle frames/wakes.
- Nonblocking input/render. Bound queued/running work and bytes; cancel obsolete work safely, check input generation before applying results. Overload never blocks input. Preserve order, protocol semantics, client progress.
- Fast unstaged path: explicit staged-state mark in all staging handlers. Test completeness across all handlers and fast/full path equivalence in test runs.

### Rendering

- Skip invisible/unchanged paint, not required commits/captures/callbacks/releases. Coalesce only replaceable updates.
- Separate scene/target damage: old/new bounds, effects, buffer history. Use committed surface/buffer transforms; full repaint if validity unknown or cheaper.
- Keep data resident, use supported acceleration/direct presentation with fallback. Replace broad waits with correct completion tracking; retain synchronization.
- One client pixel copy: commits to existing GPU texture via staging; read back on demand, don't assume CPU copy.
- Batch/reuse valid work without delaying presentation.

### Resources

- Cache/pool: owner, full key, invalidation, bounds, eviction. Free after last use; balance reuse vs pressure.
- Peer mappings count in reader RSS; keep mapped during reads, unmap after quiet period since last read, not each read.
- Hot allocation/copy: bounded reusable buffers, locality; no oversized preallocation or shrink/regrow. Retained capacity ≠ leak.
- Event-loop/callback-only cycles: no allocation/syscall except wake, client I/O, vblank request. Gate per-cycle syscalls/allocations; protocol library additions only as floor.

### Measurement

- Isolated pinned base/candidate repeats: equivalent optimized builds, renderer/workload/settings/instrumentation; report variance.
- Cover affected idle/focus/movement/cold/warm/sustained workloads. CPU, PSS/memory, GPU, wakes, frame misses, p50/p99 input-to-present as relevant; label unavailable metrics/proxies.
- Match clients' format/alpha, actual vs claimed damage, visibility, scale. Opaque full changes don't prove real apps.
- Bench-fast for iteration (no LTO, within ~5% of release wm CPU); STILRA_BENCH_PROFILE=release for reported/gate numbers. Never mix. [Build profile](../workflow/verification.md#build-profile).
- Consistent clocks, real presentation feedback; submit ≠ GPU complete. Account for profiler overhead. Software doesn't prove physical GPU gains.

### Workflow

- [Investigation](investigation.md): measure dominant cost, testable hypothesis before edit. Remove redundant work/improve algorithm/layout before specialization/parallelism; reuse mechanisms.
- Research primary docs/pinned peers for novel, risky, uncertain designs; obvious measured fixes need no broad survey.
- Best achievable fit for measured cost, not first gain. Report sources/rejected options.
- Attributable changes; verify correctness/transitions/fallbacks. Claim gains only with repeatable evidence and acceptable latency/memory tradeoffs; report uncertainty, commands, revisions, conditions.
