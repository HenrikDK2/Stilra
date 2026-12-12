# Performance

- [Usage profile](usage-profile.md).
- Improve latency, cadence, throughput, memory, energy; preserve behavior/security/quality. No hiding load with sleeps, delayed input, skipped checks or dropped required work.

### Architecture

- No per-turn bookkeeping syscall: atomic liveness/stall state, coarse background check.
- One authoritative state; derived state updates incrementally on input changes.
- Schedule from presentation feedback, park until events/deadlines, disarm finished timers; no idle redraw/wake.
- Nonblocking input/render. Bound queued/running work and payload bytes; overload must not block input. Cancel obsolete work safely, check input generation before applying results. Preserve event order, protocol semantics, client progress.
- Fast path for unstaged requests uses explicit "state staged" mark set by every staging request. Test mark completeness over all handlers; compare fast/full paths in test runs.

### Rendering

- Skip invisible/unchanged painting, not required commits, captures, callbacks or buffer releases. Coalesce only replaceable updates.
- Separate scene/target damage: old/new bounds, effects, buffer history. Use committed surface/buffer transforms; full repaint if validity unknown or cheaper.
- Keep data resident; supported acceleration/direct presentation with fallback. Replace broad waits only with correct completion tracking; retain required synchronization.
- One client pixel copy: existing GPU texture → commits straight to staging; pixel readers read texture back on demand, never assume CPU copy.
- Batch compatible operations/reuse valid intermediates without delaying presentation.

### Resources

- Caches/pools need owner, complete key, invalidation, bounds, eviction; release obsolete resources after final use. Balance reuse/recreation vs memory pressure.
- Reading mapped peer pages counts in reader RSS; keep mapped while reads continue, unmap after quiet period from last read, not per read.
- Hot allocation/copy: reuse bounded buffers, improve locality. No oversized preallocation or shrink/regrow cycles; distinguish retained capacity/leak.
- Event-loop turns/callback-only cycles: no allocation or syscall except wake, client read/write, vblank request. Gate per-cycle syscalls/allocations, protocol library's own additions only as floor.

### Measurement

- Repeat isolated pinned base/candidate with equivalent optimized builds, renderer, workload, settings, instrumentation; report variance.
- Cover sustained idle, focus, movement, cold/warm/sustained workloads as affected. Relevant CPU, PSS/memory, GPU, wakes, frame misses, p50/p99 input-to-present; label unavailable metrics/proxies.
- Bench clients match fast-path properties: format/alpha, actual change vs claimed damage, visibility, buffer scale. Opaque full changes don't prove real apps.
- `bench-fast` iteration (no LTO, within ~5% of release wm CPU); `STILRA_BENCH_PROFILE=release` for reported/gate numbers. Never mix profiles. [Build profile](../workflow/verification.md#build-profile).
- Consistent clocks, real presentation feedback; submission ≠ GPU completion. Account for profiler overhead. Software results don't prove physical-GPU gains.

### Workflow

- [Investigation procedure](investigation.md): measure dominant cost, testable hypothesis before edit. Remove redundant work, improve algorithm/layout before specialization/parallelism; reuse mechanisms.
- Research best practices (API docs, papers, maintainers) and pinned comparable code (wm: wlroots, sway, KWin, Hyprland, Mutter, Smithay) before optimization design.
- Best achievable fit for measured cost, not first improvement; report source URLs/rejected alternatives.
- Attributable changes; test correctness, transitions, fallbacks. Claim gains only with repeatable evidence and acceptable latency/memory tradeoffs; report uncertainty, commands, revisions, conditions.
