# Performance

Read before hot-path work. Single source for performance rules; run commands, slots and scenarios: [benchmarks](benchmarks/README.md).

## Architecture

- One thread, one epoll loop for events, protocol, state and input; zero idle wakeups.
- Compose damage at once, keeping scene changes separate from each target's catch-up damage; pace frame callbacks on a fixed monotonic grid (`--refresh`, default 120) or the host callback when nested.
- Present a client buffer directly whenever geometry, overlays, effects and color allow; hold it until replaced and released, then repaint fully.
- Keep composed pixels where the next frame reads them; restore anything borrowed before another paint needs it.
- Key and commit paths: no blocking I/O, allocation or logging after startup (protocol arrays, resized shadows, `fork`/`exec` excepted).
- Tracing costs one branch when disabled.
- Threads only for full-frame pixel kernels that miss budget single-threaded: fixed `stilra-sys` pool, row split, futex idle, `--render-threads 1` disables.
- Vulkan through in-house FFI in `stilra-sys`; software stays pixel reference, fallback and test default; KMS auto selects Vulkan when initialization succeeds.

## Hot-path checklist (answer in report)

- Data path: source, copies, conversions, destination; aim for one copy into final storage.
- Ownership: one owner and source of truth per datum; storage-independent APIs.
- Change rate: unchanged input costs a lookup and emits nothing.
- Budget: µs at 1080p and 5120×1440 against 8.33 ms.
- Memory: peak and retained bytes, owner, release point.
- Wakeups: zero idle; every wake has an fd or deadline.

## Rules

- Do less: work only on visible damage and skip unchanged inputs; pan retained opaque content or repaint exposed bands when a crop cannot be used.
- During interactive resize, skip relayout when only the requested client size changes and the committed scene stays fixed.
- Guard fast paths: try known candidates before broad discovery, check every condition each frame, fall back cleanly on mismatch, and give special paths a threshold where misses cost nothing.
- Move less: write into final storage, stream in chunks, batch syscalls and barriers, keep data on the device that uses it; never CPU-read GPU memory.
- Reuse: keep scratch, buffers, pools, kernels and parsed data; key caches on every relevant input including version; cache misses; bound caches by entries and bytes.
- Defer: load optional resources lazily behind a fallback, one per idle turn; prewarm costly static results off-thread.
- Never block the latency thread: offload under revocable leases and validate results on readiness, without waits or retries.
- Release: free after last use or an idle deadline; return pages; retain only what output cannot regenerate.
- Store repeated raster rows once when regenerating them costs no extra pass over output pixels.
- Wake less: arm absolute-grid deadlines only for pending work; skip redundant syscalls and empty flushes; pace refused work by deadline, not completion.
- Compute faster: cut complexity first, then hoist invariants, specialize common exact cases, and use contiguous bulk fills and SIMD with exact tails and rounding; output must stay identical.

## Measuring honestly

- Ship a bench row with every hot-path change; verify the path taken and identical output on realistic content and neighbours.
- Report p50/p99, CPU, GPU time, PSS, idle wakes and size at both sizes, against the target; leave misses with profile hints.
- Alternate old/new at least 8 pairs on a fixed base with builds finished; rerun flagged rows in isolation before deciding.
- Split latency into stages (input, client, compose, fence, flip), cold from warm, and deferred work from dispatch; use one clock across renderers and timestamp delivery at the receiver.
- Record stage times for the same worst frame and distinguish CPU submission from asynchronous GPU execution and presentation.
- Attribute missed flips to commit, readiness or scanout, and gate repaint lead on SHM and explicit-sync DMA-BUF key-to-flip, cadence and settled idle wakes.
- Measure GPU producers with real acquire fences and match presentation feedback to display-clock flips.
- Sample idle only after the compositor parks; honor test time scaling from the first commit.
- Percentiles use nearest rank; any lost sample fails the run.
- Know the limits: proxies exclude input hardware, scanout and panel; PSS splits shared pages; context switches approximate wakeups; check baseline ISA (SSE2) before trusting SIMD wins.

## Workflow

- Feature slices run hot-path smoke rows only and answer the checklist.
- Optimization: fresh agent after the feature commit, fixed base SHA, remeasure after rebase only if measured paths changed; commit wins with numbers, report rejected trials.
- Stop an area when a round's summed gains (latency, CPU, RAM, GPU, wakes) stay under 5%; binary size never counts; growth up to +16 KB per slice is pre-approved when the gate is clean.
- Tests: use optimized builds with dev assertions; start release compilation first, run independent gate stages concurrently, and keep compilation off cores running timed flows.
- Reuse a passing suite on clean main when repository inputs, compiled artifacts, execution environment and CPU affinity match.
- Queue flow suites on overlapping physical cores before timing. Overlap protocol waits in independent sessions and keep pacing and dedicated GPU measurements alone.
- Keep optional startup instrumentation and unused interpreter site initialization out of the default process path.
- Compare resolved Cargo features before merging build commands; feature unification can remove checked variants.

## Keeping this file current

- Generic rules only, one line each, no source names; numbers go in commits, benchmarks or roadmap.
- Fold a new lesson into an existing rule before adding one; correct disproved rules with a commit reference.
- Measured commits give units and update a rule or carry a `Perf-doc:` reason.
