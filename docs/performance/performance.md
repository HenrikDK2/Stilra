# Performance

- [Usage profile](usage-profile.md).
- **Top priorities** — Always-running desktop components at idle and the window manager. Check idle wakeups, redraws, CPU and retained RAM first. Measure WM focus switching and frame latency under load as well.
- Optimize the desktop environment itself. Use profiles to find desktop CPU, memory and latency costs. Isolate measurement overhead and exclude it from reported gains. Only optimize the profiler or benchmark tools when the owner explicitly requests it.
- Improve latency, cadence, throughput, memory, energy; preserve behavior/security/quality. No hiding load with sleeps, delayed input, skipped checks or dropped required work.

## Continuous optimization pairs
- The WM and idle desktop peers coordinate directly, cross-review and serialize authorized pushes. This applies to manual starts and scheduled restarts.
- Both signal readiness. The WM peer records the verified result and consecutive rounds without a gain once. Immediately start the next round together and confirm both targets before returning. Resume a stopped peer. The timer only recovers interrupted work.
- After two consecutive rounds without a verified gain, stop and delete the schedule or disable it if deletion is unavailable. Leave a checkpoint for a blocker. Never start overlapping rounds.

### Architecture

- No per-turn bookkeeping syscall: atomic liveness/stall state, coarse background check.
- One authoritative state; update derived state incrementally as inputs change.
- Schedule from presentation feedback; wait for events/deadlines, stop finished timers. No idle redraw/wake.
- Nonblocking input/render. Bound queued/running work and bytes; overload never blocks input. Cancel obsolete work safely, check input generation before applying results. Preserve event order, protocol semantics, client progress.
- Fast path for unstaged requests: explicit "state staged" mark set by all staging requests. Test mark completeness over all handlers; compare fast/full paths in test runs.

### Rendering

- Skip invisible/unchanged paint, not required commits/captures/callbacks/buffer releases. Coalesce only replaceable updates.
- Separate scene/target damage: old/new bounds, effects, buffer history. Use committed surface/buffer transforms; repaint fully if validity unknown or cheaper.
- Keep data resident; supported acceleration/direct presentation with fallback. Replace broad waits only with correct completion tracking; keep required synchronization.
- One client pixel copy: existing GPU texture → commits straight to staging; pixel readers read texture back on demand, never assume CPU copy.
- Batch compatible operations/reuse valid intermediates without delaying presentation.

### Resources

- Caches/pools: owner, full key, invalidation, bounds, eviction. Free obsolete resources after last use. Balance reuse/recreation vs memory pressure.
- Mapped peer reads count in reader RSS; keep mapped during reads, unmap after quiet period since last read, not each read.
- Hot allocation/copy: reuse bounded buffers, improve locality. No oversized preallocation or shrink/regrow; distinguish retained capacity from leaks.
- Event-loop turns/callback-only cycles: no allocation or syscall except wake, client read/write, vblank request. Gate per-cycle syscalls/allocations; only protocol library additions as floor.

### Measurement

- Repeat isolated pinned base/candidate with equivalent optimized builds, renderer, workload, settings, instrumentation; report variance.
- Cover sustained idle, focus, movement, cold/warm/sustained workloads as affected. Relevant CPU, PSS/memory, GPU, wakes, frame misses, p50/p99 input-to-present; label unavailable metrics/proxies.
- Bench clients match fast-path properties: format/alpha, actual change vs claimed damage, visibility, buffer scale. Opaque full changes don't prove real apps.
- `bench-fast` iteration (no LTO, within ~5% of release wm CPU); `STILRA_BENCH_PROFILE=release` for reported/gate numbers. Never mix profiles. [Build profile](../workflow/verification.md#build-profile).
- Consistent clocks, real presentation feedback; submission ≠ GPU completion. Account for profiler overhead. Software results don't prove physical-GPU gains.

### Workflow

- [Investigation procedure](investigation.md): measure dominant cost, testable hypothesis before edit. Remove redundant work, improve algorithm/layout before specialization/parallelism; reuse mechanisms.
- Research novel, risky or uncertain changes before editing. When gains stall in any area, study relevant techniques in primary sources and compare competing implementations at pinned revisions. Cite sources and explain which tradeoffs apply.
- Before closing that area, benchmark a different approach from the research against the best correct result on the same workload. Compare CPU, RAM and latency. Continue if gains repeat. Otherwise report the result or what blocked the retry.
- Attributable changes; test correctness, transitions, fallbacks. Claim gains only with repeatable evidence and acceptable latency/memory tradeoffs; report uncertainty, commands, revisions, conditions.
