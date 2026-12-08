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

## Preferences

- Expose every durable Stilra user preference in native config and `programs.stilra.settings`, including ordered lists such as dock pins. Restore it on restart; preserve unrelated settings on save.
- For each new or changed preference, verify Nix serialization against native config and journey-test restored behavior after a full process restart; a config reload does not count.
- Keep credentials, service-owned records and transient state with their owners.

## Agent tooling

- Files over 150 lines: `just outline`, then `just show` (whole function, once) or `just read` range. `--all` or `# allow-read` only when the full file is needed. No multi-file dumps.
- Patch with Edit after a ranged Read; new files and throwaway `/tmp` scripts with Write. No heredoc rewrites or unchanged failed retries.
- Images once per change, ≤1000 px wide, cropped to the changed region.
- Long jobs: `run_in_background` with a unique `/tmp/<branch>-<step>.log` capturing output and `EXIT=$?`. Read code while waiting; wait for notification or poll once per wait at tool max (≥300 s). Codex: `yield_time_ms: 300000` on heavy `exec_command` and on `write_stdin`/`wait` polls. No status-only calls, sleep, until/pgrep loops, Monitor or ScheduleWakeup. After exit read the log once with `rg 'EXIT|error|FAILED|panicked'`.
- State conventions in terms of behavior, appearance or implementation; keep brand and code comparisons in research notes.

## Performance

Read before hot-path work. [Benchmarks](benchmarks/README.md).

### Architecture

- One thread and epoll loop for events, protocol, state and input. Zero idle wakes.
- Batch composition damage. Separate scene and target catch-up damage. Pace callbacks by each output’s monotonic grid (`--refresh`, default 120) or nested host callbacks.
- Directly present client buffers when geometry, overlays, effects and color allow. Hold until replacement and release, then repaint fully.
- Keep composed pixels for next frame. Restore borrowed pixels before reuse.
- Key and commit paths: no blocking I/O, allocation or logging after startup (protocol arrays, resized shadows, `fork`/`exec` excepted).
- Tracing costs one branch when disabled.
- Thread only full-frame kernels that miss single-thread budget. Fixed `stilra-sys` pool, row splits, futex idle. Disable with `--render-threads 1`.
- Vulkan via `stilra-sys` FFI, auto-selected on KMS; software is pixel reference, fallback and test default.

### Hot-path checklist

- Trace source, copies, conversions and destination. Target one copy into final storage.
- Give each datum one owner and source of truth. Keep APIs storage-independent.
- Change rate: unchanged input costs a lookup and emits nothing.
- Budget: µs at 5120×1440 against 8.33 ms.
- Memory: peak and retained bytes, owner, release point.
- Wakeups: zero idle or occluded; every wake has an fd or deadline; one wake per frame.

### Rules

- Work only on visible damage and skip unchanged inputs. Pan retained opaque content or repaint exposed bands when cropping is unavailable.
- Try known fast paths first. Check per frame and fall back on mismatch. Set thresholds so misses cost nothing.
- Stream into final storage. Batch syscalls and barriers. Crop and scale textures on-device without readback. Upload damaged SHM texels only.
- Borrow decoded fields. Reuse scratch, buffers, pools, kernels and parsed data. Key caches on inputs and versions; cache misses; hash-index; bound entries and bytes.
- Invalidate nested caches only where per-source damage affects pixels.
- Reuse filter intermediates across footprints.
- Load optional resources one per idle turn with fallbacks. Prewarm costly results off-thread.
- Keep latency threads nonblocking. Use revocable leases. Validate on readiness without retries.
- Release hidden-surface buffers, uploaded SHM and regenerable pages promptly.
- Reuse staging while busy. Trim to a prefaulted floor after idle completion.
- Allocate software canvases only for software rendering or capture.
- Scope protocol lifetimes to owners. Release queued callbacks on destruction.
- Cache repeated raster rows without extra pixel passes.
- Arm absolute-grid deadlines for pending work. Skip redundant syscalls and empty flushes. Pace refused work by deadline.
- Cut complexity, hoist invariants, specialize common exact cases, skip identity filters and use bulk contiguous copies, fills and SIMD. Preserve tap order, tails, rounding and output.

### Representation and resource rules

Evidence: [research](research/2026-12-08-advanced-optimisation.md).

- Single-channel pixels as R8/A8, opaque photos as YUV420; lossy only dithered within 2/255.
- Keep no pixels above displayed size.
- Long-lived data: `Box<str>`, interned `u32` ids, small indices, packed flags.
- Share decoded assets via sealed memfd; idle heaps `MADV_COLD`, never `MADV_FREE`.
- Draw opaque unblended, solid colours as fills, soft effects at half resolution.
- Background workers at `SCHED_IDLE`; SIMD via runtime ISA dispatch.

### Measuring honestly

- Measure performance at 5120×1440 only, the owner's single output; no 1920×1080 or multi-output bench rows. Journeys keep their own sizes.
- Bench hot-path changes on realistic content, including neighbours and scroll modes. Repeat mismatched baseline captures.
- Report p50/p99, CPU, GPU time, PSS and idle wakes against targets. Profile misses.
- After builds, alternate old/new for ≥8 pairs on a fixed base. Isolate flagged reruns.
- Split input, client, compose, fence and flip latency. Separate cold, warm, deferred and dispatch work. Timestamp receivers on one clock.
- Time startup through the first usable frame with fresh or primed private caches.
- Split CPU submission, GPU execution and presentation on one worst frame.
- Attribute missed flips to commit, readiness or scanout; gate repaint lead on key-to-flip, cadence and idle wakes.
- Use real GPU acquire fences; match feedback, animation and cursor-plane changes to flips.
- Sample per-process idle memory, CPU and wakes after the desktop parks; scale test time from the first commit.
- Percentiles use nearest rank; any lost sample fails the run.
- Score CPU per event. Count shared workload samples once.
- Proxies exclude input hardware, scanout and panel. PSS splits shared pages. Verify SIMD wins against baseline SSE2.

### Workflow

- Profile real apps with WM_PROFILE in private headless sandboxes across startup, bursts, sustained load, idle and teardown.
- Vary workload, scale and renderer. Verify the original interaction.
- Start each optimization round with fresh primary-source research on the measured cost; for RAM, Rust layouts and lossless representations. Record links, candidates and results.
- Batch all tweaks into one candidate, one paired run per round; rerun only flagged rows. Pin paired revisions. One handoff per slice.
- Tests use optimized builds with dev assertions. Start release builds first, run independent gates concurrently and keep builds off timed cores.
- Reuse a clean main pass when inputs, artifacts, environment and CPU affinity match.
- Queue timed flows on overlapping cores; overlap protocol waits across sessions; run pacing and GPU measurements alone.
- Default startup skips optional instrumentation and interpreter site init.
- Before combining builds, compare resolved Cargo features.

### Maintaining performance rules

- Fold lessons into generic one-line rules. Keep evidence in commits or benchmarks. Cite commits when correcting disproved rules.
- Measured commits give numbers with units and a rule update or `Perf-doc:` reason.
