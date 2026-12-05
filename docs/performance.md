# Performance

Read before hot-path work. Single source for performance rules; run commands, slots and scenarios: [benchmarks](benchmarks/README.md).

## Architecture

- One thread and one epoll loop for events, protocol, state and input; zero idle wakeups.
- Compose damage immediately, only the damaged region; pace frame callbacks on a fixed monotonic grid (`--refresh`, default 120) or the host callback when nested.
- Opaque SDR top surface, effects off: visible pixels stay in the output frame, clipped ones in the shadow; restore the shadow before another paint needs it.
- Composed opaque SHM may stay referenced through layout and import.
- Present an opaque output-sized client buffer directly when geometry, overlays, effects and color permit; hold it through replacement and host release; repaint fully on resume.
- Direct present: headless reads the mapping, nested shares shrink-sealed SHM, KMS copies damage into scanout; LINEAR dma-bufs present directly on headless and the KMS primary plane.
- Key and commit paths: no blocking I/O, allocation or logging after startup; owned protocol arrays, resized shadows and `fork`/`exec` excepted.
- Tracing: preallocated buffer, one branch when disabled.
- Pixel worker pool in `stilra-sys`: split full-frame kernels by rows only when single-thread SIMD misses 8.33 ms at 5120×1440; small damage stays on main.
- Pool size fixed at startup (min(8, CPUs/2), `--render-threads 1` disables); futex idle, no shared mutable state outside frame buffers.
- Zero-copy: `linux-dmabuf` v4, `wp_presentation`, direct scanout (`--scanout auto|off`, KMS off until hardware run passes).
- Vulkan via in-house FFI in `stilra-sys` (render node, implicit layers off); `--renderer auto` picks Vulkan only when it wins every row.
- Software renderer stays pixel reference, device-loss fallback and `just test` default; FFI structs carry size and offset asserts.

## Hot-path checklist

- Trace source, copies, conversions and destination; target one large copy.
- Give each datum one owner and source of truth; keep APIs storage-independent.
- Report change rate; unchanged input costs a lookup.
- Budget µs at 1080p/5120×1440 against 8.33 ms.
- Cull hidden, unchanged and off-view work.
- Report peak and retained bytes, owner and release point.
- Require zero idle wakeups and an fd or deadline per wake.

## Latency thread

- Keep batched input flush.
- Offload blocking work under revocable leases; validate on readiness without waiting or unrelated retries.
- Bound idle steps with resumable cursors; use eventfd for heavy jobs.
- Retire mappings on a bounded worker after flush; drain result-free completions on next release.
- Use shared pool bands ≥16,384 px only when single-thread SIMD misses budget.

## Damage

- Damage old and new move/resize bounds; unchanged inputs emit nothing.
- Reuse opaque output for first-overlay full damage; skip opaque swipe underlay writes when capture permits.
- Merge translated damage only when exact and renderer-beneficial.
- Write only outstanding damage per slot; keep uniform backdrops while color and bounds match.
- Check all fallback conditions per frame; switch paths and invalidate caches on mismatch.
- Set size thresholds for special paths with near-free misses.
- Clamp effect input; cull clipped parts before mask lookup; blend sparse masks at edges and corners.
- Reconcile changed objects; build tables/indexes once across unchanged reloads.
- Give exact ratios/unscaled draws dedicated loops; blend from source without row gathers.
- Parse only requested key-file group, keys and locales; skip unused allocations.

## Caches

- Key on all relevant inputs, excluding transient state; include analyzer version.
- Cache drawn pixels scaled and premultiplied; draw 1:1; rasterize vectors once per source, size and scale.
- Borrow keys for allocation-free hits; cache misses; search likely locations first.
- Skip optional startup/draw I/O; queue misses, show fallback, load one per idle turn and repaint dependents.
- Load the selected device driver first; discover on miss.
- Prefer shipped indexes; walk by device/inode, cache directory stamps and stat only directories on warm start.

## Data movement

- Write into final storage; reuse matching inputs across buffer types; side readers use existing data.
- Bound scratch/uploads to content; preserve solids through import/draw with single-pixel scrims, bounded integral-scale dialog SHM and solid GPU quads.
- Share solid kernels; leave untouched zeroed pixels alone.
- Stream rows/chunks; match source alignment for bulk copies.
- Batch syscalls without widening data; avoid per-row helper calls.
- Map bulk SHM writes; fault-guard shrinkable pools.
- Never CPU-read GPU memory; pass plane acquire fences to kernel without copies.
- Pin only when required, off latency thread.

## Memory

- Reuse active scratch and released SHM; shrink scratch on departure; cap SHM bytes and idle lifetime.
- Queue recurring jobs by value in reusable storage; preserve completion signals.
- Cap caches by entries and bytes; share one loaded copy per font file.
- Prepare large data just-in-time; drop cold pages after complete import.
- Free after last use or idle deadline, including write-once pages; return pages via dedicated mappings.
- Retain only data output cannot supply; reclaim storage the next update will not rewrite.
- Compact uniform data; size tables by measured bytes and cache fit.

## GPU

- Merge damage into few boxes; batch upload barriers.
- Keep filter intermediates on GPU; refilter changed cells.
- Upload source-size pixels; sample at draw time; scale CPU pixels on demand.
- Move per-tap math to CPU or recurrence; give shared reductions a pass.
- Avoid renderer fallback for transient content.

## Wakeups

- Arm monotonic absolute-grid deadlines only for pending work; rearm only for earlier deadlines.
- Skip redundant syscalls and empty flushes; disarm idle watchdogs.
- Pace refused work by future deadline, never by completion.
- Reuse receive buffers and accumulate partial reads.
- Honor test time scaling from first commit.

## Compute

- Cut complexity before tuning; filter candidates before matching.
- Parallelize independent checks and share costly inputs; serialize full checks across worktrees.
- Run optimized wall-budget flows with dev assertions.
- Reuse kernels, pools and caches; parse once into borrowed slices.
- Tabulate channel transforms per tuning change; cache interpolation in original order.
- Preserve exact SIMD tails, packed weighted sums, per-pass rounding and quantization.
- Compare shader arithmetic/lookups on target GPU; test pixel caches on flat/high-entropy content.
- Pass hot-kernel inputs separately; use inline xor/or reductions for small equality blocks.
- Hoist invariants; retime inner-loop refactors; accumulate separable taps across contiguous rows in tap order.
- Prewarm large static wallpaper blur off-thread; coalesce broad damage into one job; draw unfiltered pending a matching generation.

## Measuring honestly

- Ship bench rows; verify path and identical output; use realistic content and neighbours; label synthetic extras.
- Report p50/p99, CPU, GPU time, PSS, idle wakes and binary size at both sizes; skip benchmark-only tricks.
- Separate deferred work from dispatch; reuse pools and copy damage on stable layouts.
- Report cost versus target; leave misses with profile hints.
- Alternate old/new at least 8 pairs on a loaded machine; finish builds and lint first; compare medians and minima.
- Separate cold first use from steady work; attribute launch costs with traces, time untraced runs.
- Sample idle after the compositor parks; keep a peer connected for subscription tests.
- Split key receipt, client draw and flip; use one fake KMS clock across renderers; schedule Vulkan flips after the fence.
- Split refresh at client commit, end at flip completion; separate pacing from callback transport.
- Time GPU recording through fence and bulk staging through frame completion; cold blur separate from warm hits.
- Measure overlay opens, underlay commits and dialog redraws separately; slot copies separate from paint; match new layers' first commit to its callback.
- Benchmark display overlays with readback active and check software neighbours.
- Baseline x86-64 blends: SSE2 lacks packed 32-bit multiply; compare runtime AVX2 dispatch or target flags.
- Percentiles use nearest rank; any lost sample fails the run; timeouts and nonmonotonic sequences count separately.
- Startup is process creation to readiness plus a successful connect, warm filesystem caches.
- Limits: software proxies exclude keyboard hardware, kernel input, scanout and panel; CPU is kernel ticks; context switches approximate wakeups; PSS splits shared pages.

## Workflow

- Feature slices run only hot-path smoke rows unless brief overrides; report checklist and rows.
- Lead starts a fresh optimization agent after feature commit; compare once on fixed base SHA; remeasure after rebase only for changed measured paths.
- Smoke edited scenarios; report known bugs without reruns; commit wins with numbers; report tables and rejected trials.
- Stop below 10% summed round gains in latency, CPU, RAM, GPU time and wakes; binary size never counts.
- Binary growth up to +16 KB per slice pre-approved when gate clean; record in commit message.

## Keeping this file current

- Rules only, one line each; numbers go in commits, benchmarks or roadmap.
- Merge generic lessons, including rejections; correct disproved rules with commit references.
- Use generic rules without source names.
- Measured commits give units; update rules or add `Perf-doc:` reason; report doc SHA or reason.
