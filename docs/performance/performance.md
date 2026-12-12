# Performance

- [Usage profile](usage-profile.md). Prioritize idle desktop services and WM: CPU, wakes, redraws, retained RAM; focus switching/frame latency under load.
- Profile desktop CPU, RAM and latency; exclude measurement overhead. Optimize profilers/benches only on owner request.
- Improve latency, cadence, throughput, memory, energy; preserve behavior/security/quality. No sleeps, delayed input, skipped checks or dropped required work to hide load.

### Architecture

- Avoid waste: filter early, skip irrelevant/unchanged work, compute on demand. One source of truth; track dependencies, update derived state incrementally, invalidate narrowly.
- Event/deadline-driven; pace from presentation feedback, disarm finished timers. No idle redraw/wake. Atomic liveness/stall state, coarse background check, no per-turn bookkeeping syscall.
- Nonblocking input/render. Bound work/bytes; prioritize critical paths, backpressure without blocking input. Cancel obsolete work safely, validate input generation before publishing. Preserve event order, protocol semantics, client progress.
- Improve algorithmic complexity; avoid scans, lookups, conversions and dispatch. Choose structures/layout for access patterns; hoist invariants, amortize setup, specialize/vectorize measured hot paths.
- Unstaged fast path: explicit staged-state mark in every staging handler; test completeness and fast/full equivalence.
- Reduce contention, handoffs, shared writes and barriers. Parallelize independent work only for net benefit; preserve order and lifetimes.
- Batch compatible operations, coalesce only replaceable updates, reuse valid intermediates without delaying presentation.

### Rendering

- Cull invisible/unchanged paint, not required commits/captures/callbacks/buffer releases. Separate scene/target damage: old/new bounds, effects, buffer history. Use committed surface/buffer transforms; full repaint if validity unknown or cheaper.
- Minimize data movement: resident data, fewer copies/readbacks/conversions; supported acceleration/direct presentation with fallback. Track completion instead of broad waits; preserve synchronization.
- One client pixel copy: existing GPU texture → commits straight to staging; pixel readers read texture back on demand, never assume CPU copy.

### Resources

- Don’t keep apps running in the background when unused. Start them on demand, keep shortcuts instant, and close them when their work is finished. Exceptions must be justified by an ongoing task or measured startup delays.
- Caches/pools: owner, full key, invalidation, bounds, eviction. Free obsolete resources after last use; balance reuse vs memory pressure. Avoid duplicate representations and fragmentation.
- Reuse bounded buffers, favor compact contiguous data/locality; no oversized preallocation or shrink/regrow. Retained capacity ≠ leak.
- Peer mappings count in reader RSS; keep during reads, unmap after quiet time since last read, not per read.
- Gate event-loop turn/callback-only allocations/syscalls: none except wake, client read/write, vblank request; protocol library additions only as floor.

### Measurement

- Isolated pinned base/candidate repeats: equivalent optimized builds, renderer, workload, settings, instrumentation; report variance.
- Cover affected sustained idle, focus, movement, cold/warm/sustained workloads. CPU, PSS/memory, GPU, wakes, frame misses, p50/p99 input-to-present; label unavailable metrics/proxies.
- Match client format/alpha, actual vs claimed damage, visibility, buffer scale. Opaque full changes don't prove real apps.
- `bench-fast` iteration (no LTO, within ~5% of release WM CPU); `STILRA_BENCH_PROFILE=release` for reported/gate numbers. Never mix. [Build profile](../workflow/verification.md#build-profile).
- Consistent clocks, real presentation feedback; submission ≠ GPU completion. Software results don't prove physical-GPU gains.

### Workflow

- [Investigation](investigation.md): measure dominant cost; testable hypothesis before edit. Remove waste, improve algorithms/layout before specialization/parallelism; reuse mechanisms.
- Research novel/risky/uncertain changes before edits. When gains stall, study primary sources and pinned competing implementations; cite applicable tradeoffs.
- Before closing area, benchmark a different researched approach vs best correct result on same workload (CPU, RAM, latency). Continue repeatable gains; otherwise report result/blocker.
- Attributable changes; test correctness, transitions, fallbacks. Claim repeatable gains with acceptable latency/memory tradeoffs; report uncertainty, commands, revisions, conditions.
