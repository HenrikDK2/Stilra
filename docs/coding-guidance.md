# Coding guidance

## Code style

- Use blank lines between items, methods and logical phases.
- Separate block statements except at block entry; keep leading comments attached. Separate a tail expression or final return after ≥2 statements. Apply to Python compound statements too.
- Run `scripts/checks/check-quality.py --fix <changed files>` for `packed-items` and `body-spacing`. Only lead may run it without paths.
- Write one statement per line, including the body of a Python conditional or loop.
- Use descriptive names beyond five lines. Reserve single letters for short closures, indices, dimensions and coordinates.
- Aim for ≤80 code lines per function. Extract named steps.
- Name protocol and ABI constants (e.g. `KEY_ENTER`).
- For protocol constructors, satisfy the dispatch API’s initialization contract on every return path. Report rejection through the request’s error channel and publish shared state only after validation.
- Put comments about a block above the code they explain.
- Use named structs for cross-function tuples with three fields or two of the same type.
- Model distinct outcomes with enums. For lookups, test absence and failure separately.
- For staged updates, name the three operations when omission preserves a value, clearing removes it and setting replaces it. Carry that distinction through commit and replay.
- Give each action a stable typed identity. Derive its label, shortcuts and dispatch from that identity so reordering or renaming an item preserves its behavior.
- Distinguish deadlines from durations in APIs. Use clock and duration types where they fit; name the clock and unit when raw timestamps cross a boundary.
- Make behavior choices readable at the call site. Use an enum for mutually exclusive modes and named fields for independent options when positional booleans obscure intent.
- For staged changes, identify when ownership transfers. Check cancellation before publication and cleanup failure after publication.
- Preserve native identities through storage and dispatch. Test exact round trips and reject unrepresentable values before conversion.
- Extract repeated logic into a helper on the second copy.
- Prefer plain implementations to macros.
- Format macro bodies like expanded Rust and document an example expansion.
- Document central state structs, non-obvious fields, and invariants with `///`.
- Use `#[expect(lint, reason = "...")]` for justified exceptions.
- Fix quality lint failures in code. Keep existing backlog limits from growing.

## Performance

Read before hot-path work. See [benchmark commands, slots and scenarios](benchmarks/README.md).

### Architecture

- One thread and epoll loop for events, protocol, state and input. Zero idle wakes.
- Batch composition damage. Separate scene and target catch-up damage. Pace callbacks by each output’s monotonic grid (`--refresh`, default 120) or nested host callbacks.
- Directly present client buffers when geometry, overlays, effects and color allow. Hold until replacement and release, then repaint fully.
- Keep composed pixels for next frame. Restore borrowed pixels before reuse.
- Key and commit paths: no blocking I/O, allocation or logging after startup (protocol arrays, resized shadows, `fork`/`exec` excepted).
- Tracing costs one branch when disabled.
- Thread only full-frame kernels that miss single-thread budget. Fixed `stilra-sys` pool, row splits, futex idle. Disable with `--render-threads 1`.
- Use `stilra-sys` Vulkan FFI. Software is pixel reference, fallback and test default. KMS auto selects Vulkan after successful init.

### Hot-path checklist

- Trace source, copies, conversions and destination. Target one copy into final storage.
- Give each datum one owner and source of truth. Keep APIs storage-independent.
- Change rate: unchanged input costs a lookup and emits nothing.
- Budget: µs at 1080p and 5120×1440 against 8.33 ms.
- Memory: peak and retained bytes, owner, release point.
- Wakeups: zero idle; every wake has an fd or deadline.

### Rules

- Work only on visible damage and skip unchanged inputs. Pan retained opaque content or repaint exposed bands when cropping is unavailable.
- Skip interactive resize relayout when requested client size changes but committed scene stays fixed.
- Try known fast paths first. Check per frame and fall back on mismatch. Set thresholds so misses cost nothing.
- Stream into final storage. Batch syscalls and barriers. Crop and scale textures on-device without readback. Upload damaged SHM texels only.
- Borrow decoded fields. Reuse scratch, buffers, pools, kernels and parsed data. Key caches on inputs and versions; cache misses; bound entries and bytes.
- Invalidate nested caches only where per-source damage affects pixels.
- Reuse filter intermediates across footprints.
- Reuse screenshot pixels. Compare PNG effort, publication latency and bytes.
- Load optional resources one per idle turn with fallbacks. Prewarm costly results off-thread.
- Keep latency threads nonblocking. Use revocable leases. Validate on readiness without retries.
- Return regenerable pages after last use or idle.
- Reuse staging while busy. Trim to a prefaulted floor after idle completion.
- Allocate software canvases only for software rendering or capture.
- Scope protocol lifetimes to owners. Release queued callbacks on destruction.
- Cache repeated raster rows without extra pixel passes.
- Arm absolute-grid deadlines for pending work. Skip redundant syscalls and empty flushes. Pace refused work by deadline.
- Cut complexity, hoist invariants, specialize common exact cases, skip identity filters and use bulk contiguous copies, fills and SIMD. Preserve tap order, tails, rounding and output.

### Measuring honestly

- Bench hot-path changes. Verify paths and pixels on realistic content, including neighbours and scroll modes at each size. Repeat mismatched baseline captures.
- At both sizes report p50/p99, CPU, GPU time, PSS and idle wakes against targets. Profile misses.
- After builds, alternate old/new for ≥8 pairs on a fixed base. Isolate flagged reruns.
- Split input, client, compose, fence and flip latency. Separate cold, warm, deferred and dispatch work. Timestamp receivers on one clock.
- Time startup through the first usable frame with fresh or primed private caches.
- Separate CPU submission, GPU execution and presentation on the same worst frame.
- Attribute missed flips to commit, readiness or scanout, and gate repaint lead on SHM and explicit-sync DMA-BUF key-to-flip, cadence and settled idle wakes.
- Use real GPU acquire fences. Match feedback, animation cadence, and cursor-plane changes to display-clock flips.
- Sample per-process idle memory, CPU and wakes after the desktop parks; honor test time scaling from the first commit.
- Percentiles use nearest rank; any lost sample fails the run.
- Score CPU per event. Count shared workload samples once.
- Proxies exclude input hardware, scanout and panel. PSS splits shared pages. Context switches approximate wakes. Verify baseline ISA (SSE2) for SIMD wins.

### Workflow

- Profile real apps with WM_PROFILE in private headless sandboxes across startup, bursts, sustained load, idle and teardown.
- Vary workload, scale and renderer. Coordinate slots and edits. Verify the original interaction.
- Run smoke rows and checklist. Pin paired revisions. Follow performance phase rules for round handoffs and rebases.
- Before each round or focus change, check claims and merged fixes. Record wins, rejects and noise. Exhaust current costs, then claim the next ranked unowned area.
- Tests use optimized builds with dev assertions. Start release builds first, run independent gates concurrently and keep builds off timed cores.
- Reuse a clean main pass when repository inputs, artifacts, environment and CPU affinity match.
- Queue timed flows on overlapping cores. Overlap protocol waits in independent sessions. Run pacing and dedicated GPU measurements alone.
- Exclude optional startup instrumentation and unused interpreter site initialization from default startup.
- Before combining builds, compare resolved Cargo features to preserve checked variants.

### Maintaining performance rules

- Fold lessons into generic one-line rules. Keep evidence in commits or benchmarks. Cite commits when correcting disproved rules.
- Measured commits give numbers with units and a rule update or `Perf-doc:` reason.
