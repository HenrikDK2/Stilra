# Profile the desktop

From a terminal inside the Stilra session, run `stilra-profile record 30s`.
Reproduce the slow interaction while it records, and leave the desktop idle
briefly if idle cost matters. To control the capture manually, use
`stilra-profile start`, `stilra-profile status`, and `stilra-profile stop`.
Use `--perf` on `record` or `start` to opt in to deep call-stack sampling.

`stilra-profile scenario --workload NAME` guides a five-phase capture and
writes a combined report. Add `--step` to end each phase with Enter. Give
both captures the same workload label and repeat the same interactions.
`record` and `start` also accept `--workload NAME`.

`stilra-profile diff BASELINE CANDIDATE` emits paired p99 frame-time deltas
and miss counts as JSON. `stilra-profile gate BASELINE CANDIDATE` exits 0
for a clean pair, 1 for a regression and 2 for invalid evidence. The
default limit is a 5% increase, with at least 100 timed frames per compared
output. Override these with `--max-regression-percent` and `--min-frames`.
Compare captures on the same boot, renderer, output geometry and scale,
refresh rate, configuration and capture mode, with comparable durations.
Build IDs may differ. Diff exits 2 for invalid evidence and 0 for valid
pairs, including regressions. Rebuild saved reports before comparing them
if the raw artifacts changed.

Give the lead the directory printed after recording. It is under
`$XDG_STATE_HOME/stilra/profiles/` (default `~/.local/state/stilra/profiles/`).
The capture may include app identities, window information, process names,
configuration paths and perf symbols. Review it before sharing.

- Read `report.md` for ranked findings, deadline causes, stage and latency
  percentiles, worst frames, process costs and idle sources.
- Use `report.json` for full lists and distributions, including sample counts.
- Read `collector.evidence.json` for versioned coverage. A clock mismatch,
  overwritten events, exhausted lanes or a shorter recording window can
  make timing comparisons invalid. F12 still saves observed findings and
  coverage with optional capabilities absent.
- Open `trace.json` in [Perfetto UI](https://ui.perfetto.dev).
  Perfetto Trace Processor also reads the Chrome Trace Event JSON.
- Keep the raw `wm.trace.json`, component traces, `frames.jsonl`,
  `session.json`, `capture.json`, `samples.jsonl`, and the optional perf data
  and status files.
  Run `stilra-profile report DIR` to rebuild the merged trace and both reports.

## What the recording measures

- Chrome Trace Event spans and counters share Linux monotonic time. The
  instrumented producers supply presentation observations and attributed
  deadlines. Missing observations appear as null or an em dash. Stage times
  can overlap. A reported latency reaches observed presentation, with hardware
  input and panel scanout outside that measurement.
- Set `STILRA_PROFILE=1` before login to record continuously. The rolling rings
  have a 16 MiB budget per process. They reserve uninitialized storage and
  fault in pages as samples arrive. The compositor reserves half the sample
  slots for frame, repaint wait, dispatch and deadline evidence, a quarter for
  other main-thread events and a quarter for up to 16 shared thread lanes.
  Other processes divide their sample slots across the shared lanes.
  Set `STILRA_PROFILE_RING_MIB` to an integer from 1 to 256 before login to
  change the per-process budget. A dump also needs temporary snapshot memory.
  The producer writes its trace on request. A raw `dump` on
  `$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY.profile` snapshots retained events while
  recording continues. Starting a new capture clears its history.
  `overwritten_events` counts older events replaced in each ring.
  `dropped_events` counts attempts rejected when producer lanes were exhausted.
  The coverage window and loss counts are exported with snapshot copy time.
- Presentation cadence compares observed distinct presentations per second
  with configured refresh. After overwrite, the report also estimates the
  rate across the retained main-loop tail. KMS poll spans report time with no
  repaint demand, time awaiting a flip or vblank, and time paced by the
  repaint timer. Older captures without these spans leave wait time unknown.
- Deadline evidence can name dispatch, commit scheduling, readback or CPU
  scaling ahead of compose. Presentation slip records a late flip after
  observed on-time submission and GPU completion. Stale content can appear
  on an on-time flip. Missing evidence remains unobserved.
- The longest CPU scale and readback spans link to their surface and buffer
  metadata. GPU clock findings flag slow frames near core samples below half
  the observed peak. Sampling establishes timing overlap.
- Nested presentation uses timestamps from the host's Wayland presentation
  protocol when the host uses `CLOCK_MONOTONIC`.
- Commit rates count compositor-applied generations. Commit latency uses
  generations with observed presentation. The report groups a surface under
  its app when a frame supplies the app ID.
- The collector samples every two seconds plus the capture boundaries. It
  tracks the compositor, registered Stilra processes and same-user
  processes that advertise the session's Wayland display.
  CPU percent is relative to one core. Thread and engine deltas require
  observations at both interval boundaries. Short-lived work can escape
  sampling. Peak memory means the highest observed sample.
- The wakeup column uses voluntary context-switch deltas as a proxy, grouped by
  observed process. Idle rows use sample intervals inside gaps of at least
  two seconds between observed presentations, or between frame markers when
  the producer has no presentation timestamps. Actual waker attribution
  requires scheduler tracepoints such as `sched_wakeup` in `perf sched` or PowerTOP's
  kernel event accounting. Run-queue wait comes from `schedstat`.
- GPU times sum nonnegative DRM engine deltas and can exceed wall time
  across engines. Memory prefers resident bytes where reported and falls
  back to total bytes. Shared allocations may appear under several clients.
  The Vulkan memory-budget extension reports the calling process's estimated
  heap usage. Driver fdinfo lets an external collector sample several
  processes without injecting an overlay such as MangoHud or requiring debugfs.
- Deep capture samples the compositor and running session components.
  `stacks.md` lists the leading chains. `stacks.evidence.json` includes weighted
  CPU and off-CPU stacks for measured windows and causes. Unavailable perf
  sources keep their diagnostic.
  Set `NIX_DEBUG_INFO_DIRS` to the matching package debug output's
  `lib/debug` directory before rebuilding a report with split symbols.

## Memory

- Rank host RAM by aggregate PSS and by process and mapping source. PSS
  apportions shared pages. Growth compares the first and last observations
  and can flag retention. Use raw samples to inspect RSS, mapped size,
  SHM pool counts, swap and the kernel's anonymous, file and SHM PSS totals.
- Mapping names identify visible memfd and DRM objects. Linux often leaves
  worker stacks, allocator arenas and imported GPU objects unnamed. A pool
  count covers distinct backing files mapped by the sampled process.
- Renderer and toolkit counters show retained buffers and cache payloads.
  Keep these separate from PSS and DRM totals because they can describe
  the same pages. Effect and staging sizes describe backing payloads.
  Vulkan heap estimates appear when the driver exposes `VK_EXT_memory_budget`.
- Profiler rings show reserved payload capacity and occupied sample bytes.
  Occupied bytes can drop on reset while previously touched pages stay resident.
  Compare process PSS in matched runs for the resident cost of enabling profiling.
- An older capture without mapping samples can still show its original process
  totals. A rolling dump contains the retained in-process counters.
- Allocation lifetime evidence ranks retained bytes by allocation stack and
  process generation. For opt-in heaptrack captures, put the compressed
  snapshots in the report directory as `heaptrack.<component>.<pid>.zst`.
  Report generation uses `heaptrack_print` when available.

References: [Perfetto import](https://perfetto.dev/docs/getting-started/other-formats),
[procfs](https://docs.kernel.org/filesystems/proc.html),
[PSI](https://docs.kernel.org/accounting/psi.html),
[schedstat](https://docs.kernel.org/scheduler/sched-stats.html),
[DRM fdinfo](https://docs.kernel.org/gpu/drm-usage-stats.html),
[Vulkan memory budget](https://registry.khronos.org/VulkanSC/specs/1.0-extensions/man/html/VK_EXT_memory_budget.html),
[MangoHud](https://github.com/flightlessmango/MangoHud),
[Sysprof](https://developer.gnome.org/documentation/tools/sysprof.html),
[perf](https://github.com/torvalds/linux/blob/master/tools/perf/Documentation/perf.txt),
[PowerTOP](https://github.com/fenrus75/powertop).
