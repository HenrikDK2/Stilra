# Plan: profiler that explains idle CPU and RAM down to function/call site

## Context
Owner: wm idle 1% CPU (kwin 0.1%) and 381 MB RSS (kwin 100 MB; target < 80 MB); mouse motion spikes to 4%. Next session must be able to fix all of it from one profile taken at idle, so the profiler has to name the code (function / call site) behind every MB and every wakeup. Owner also wants:
- `STILRA_PROFILE` on → the whole session is recorded; the profile key (Mod+Shift+F12) saves everything so far.
- `STILRA_PROFILE` off → the key records the **next 30 s**, with a notification at start and when the file is saved.

Today (code map of `libs/support/trace/src/profile/*`, `packages/wm/wm/src/profile/*`, `libs/support/profile/stilra_profile/*`, owner capture 20261209T053245):
- No in-process stack sampler; CPU stacks only via opt-in external `perf --call-graph dwarf` at 997 Hz (`stilra_profile/perf.py`) → "cpu/off_cpu/heap: unavailable" in the owner report.
- No allocator hooks (glibc System malloc); heaptrack ingest exists (`stacks.py:156`) but nothing drives it.
- Manual memory gauges (`trace/src/profile.rs:42`, `wm/src/profile/memory.rs`) only at dump time, ~200 MB of pixel buffers, overlapping, no coverage figure; wm Pss_Anon 315 MiB → ~100+ MiB unexplained; `memory.snapshot.json` has only `smaps_rollup`; `[heap]`/anon/`[anon:*]` all merge into "Heap/anonymous".
- Wakeups counted per epoll token (`libs/platform/sys/src/event/wakeups.rs`) with handler time, but not which timer/call site armed them; no per-thread CPU time.
- Profiler cost itself: 128 MiB ring reserved (11.5 resident), resource sampler 4 Hz wall-clock thread = 0.6% of a core ≈ half of the wm's idle 1%.
- Builds already ship frame pointers + split debug info (`nix/packages.nix:33-34` `separateDebugInfo`, `-C force-frame-pointers=yes`); release `debug = 2`, `strip = false`.

Research (≈60 sources read by two research passes; key ones): perf_event_open(2), timer_create(2), Gregg off-CPU/wakeup flame graphs + "Return of the Frame Pointers", Fedora frame-pointer change (≤1–2% cost), pprof-rs, framehop, samply, blazesym, HdrHistogram, niri redraw loop, KWin cursor-plane bugs, Perfetto heapprofd design + native heap profiler, tcmalloc sampling, jemalloc heap profiling/TUNING, kernel proc/smaps docs, PR_SET_VMA_ANON_NAME, malloc_trim/malloc_info, kernel DRM usage stats + amdgpu_fdinfo, Firefox about:memory + DMD, RADV host-memory investigation, Rust forum "Bevy memory not in heap profilers" (heap profilers saw 60 of 200 MB; rest = GPU mappings, memfd, libs, stacks), KDE bugs 502013/500792. Conclusions used below:
1. Sample on **CPU time** (perf `TASK_CLOCK`/`CPU_CLOCK` or `CLOCK_THREAD_CPUTIME_ID` timers), never wall clock: zero samples and zero wakeups at idle; samples land only where CPU is burned. Kernel walks frame pointers → no in-process unwinder, no signal-handler deadlocks.
2. Heap profiler alone explains only part of RSS → two layers: kernel truth (smaps by VMA class, named anon mappings, fdinfo) + sampled heap by call site; explicit **unclassified** bucket (Firefox rule: > 10–20% means a missing reporter).
3. Heap sampling like tcmalloc/heapprofd: geometric byte countdown (mean 512 KiB), unbiased weights, frame-pointer stack walk, live table keyed by pointer; ~one subtract+compare per allocation when not tripping.
4. Allocator retention is a separate number (malloc_info `system` vs live) → tells "fragmentation/retention" from "live data".

## Workers (two, parallel, non-overlapping paths)

### PF6 — recording, CPU and wakeups
1. **Session recording (env on).** Replace the 128 MiB in-RAM ring with a small RAM buffer (≈4 MiB wm, 1 MiB others) drained by a writer thread that appends zstd-compressed segments to `~/.local/state/stilra/profiles/session-<boot>-<pid>/` (blocking on buffer fill, not a timer). Disk cap (default 2 GiB, config `profile-session-max`), oldest segments pruned with a marker. Key → seal current segment, package whole session so far into the zip (`~/stilra-profile-*.zip` as today) with report.
2. **On-demand 30 s (env off).** Key starts all collectors (trace, CPU sampler, heap sampler, resource sampler) for 30 s, then dumps; notifications via stilra-notify: "Profiling for 30 s…" and "Profile saved: <path>" (click opens Files at it). Second press during capture = stop early and save. Journey covers both modes.
3. **CPU sampler in-process.** `perf_event_open(PERF_COUNT_SW_TASK_CLOCK, ~199 Hz, SAMPLE_TID|IP|CALLCHAIN|TIME, pid=0, inherit)` + mmap ring, drained by a thread blocked on the perf fd with a large `wakeup_watermark` (no timers). Fallback when `perf_event_paranoid` forbids: per-thread `timer_create(CLOCK_THREAD_CPUTIME_ID, SIGEV_THREAD_ID)` + frame-pointer walk in a preallocated, malloc-free handler. Status says which mode/why. Samples stored as raw addresses + build-id/module map; symbolized offline by `stilra-profile` (blazesym or addr2line with the Nix `debug` output via build-id; through the `.wm-wrapped` wrapper). Same sampler in panel/notify/wallpaper/portal via `libs/facade/app/src/profiling.rs`.
4. **Per-source attribution.** Event loop sets a thread-local "current source" (epoll token / timer name / wayland client / input device) around each dispatch; sampler correlates by tid+time → flame graph split per wakeup source. Per dispatch: `CLOCK_THREAD_CPUTIME_ID` delta + count + HdrHistogram per source; "dispatch with no work" counter; per-timer registry (name, period, fire count, **arming call site** captured via frame-pointer walk at arm time); per-thread CPU time from `/proc/self/task/*/stat`.
5. **Frame/motion chain.** Count redraws without damage, full vs damaged-rect composes, cursor path (plane/gpu-pass/cpu) and per pointer-motion event: events per frame, CPU per event, why cursor-only path was refused.
6. **Profiler self-cost ≈ 0 at idle.** Resource sampler: no fixed 4 Hz wall clock at idle — adaptive (1 Hz light reads, smaps_rollup every 10 s or on RSS change > 1 MiB, full rate only while frames are produced); report profiler CPU/RSS separately and subtract from wm figures. Budget: profiler adds < 0.05% CPU and < 8 MB RSS at idle with env on.
- Owns: `libs/support/trace/src/profile/{recorder,control,resources*}`, `libs/platform/sys/src/event/wakeups.rs`, `packages/wm/wm/src/profile/{capture,dump,offload}.rs`, `libs/facade/app/src/profiling.rs`, `stilra_profile/{record,perf,stacks,report}` CPU/idle sections, notify integration.

### PF7 — memory attribution
1. **Kernel truth for the wm itself at dump:** full `/proc/self/smaps` per VMA → classes: `[heap]`, glibc arenas (anon mmaps from malloc), named anon (`[anon:stilra:*]`), memfd/shm (client pools, by client), `/dev/dri` + `anon_inode:*` driver mappings, libs text/data per .so (libvulkan_radeon, libLLVM…), thread stacks per thread, profiler; Rss/Pss/Private per class; **unclassified** line.
2. **Name our mappings:** `prctl(PR_SET_VMA, PR_SET_VMA_ANON_NAME)` on every region we mmap (canvases, pixel copies, rings, scratch, shm pool maps), memfds named `stilra:<owner>`; helper in `stilra_sys` used everywhere.
3. **Sampling `#[global_allocator]`** (wm + components, behind runtime toggle, on whenever profiling is on): per-thread geometric countdown (mean 512 KiB, env-tunable), frame-pointer stack capture on trip, live table keyed by ptr (weight, stack id, subsystem tag, alloc time), subtract on free; RAII subsystem tags (wayland, shm, dmabuf, render, input, fonts, icons, config, profiler). Dump: top call sites by **live** bytes, by growth since session start, per subsystem; `heap-unclassified`. Off → one branch per alloc.
4. **Allocator retention:** `mallinfo2`/`malloc_info` per arena at dump → live vs held vs released; `stilra profile trim` runs `malloc_trim(0)` and reports the RSS delta (diagnostic; MI decides on fixes like `M_ARENA_MAX`).
5. **GPU/driver:** fdinfo (vram/gtt/cpu, shared, evicted) already sampled — keep; add `VK_EXT_device_memory_report` (if RADV exposes it) logging each device allocation with size/type/heap + our call-site tag; Vulkan objects (images, buffers, pipelines, caches) gauge; host-side driver memory = libvulkan_radeon/LLVM mappings + heap samples whose stacks are inside the driver.
6. **Gauges continuous + coverage:** gauges sampled with the resource sampler (cheap), plus missing owners (font cache, icon cache, glyph atlases, scratch/row buffers, per-client protocol state, config); report "gauges explain X% of Pss_Anon".
- Owns: `packages/wm/wm/src/profile/{memory,evidence}.rs`, `libs/platform/sys` allocator + VMA naming helpers, gauge call sites, `stilra_profile/{memory,proc}.py` and the memory report section.

### Shared report (each worker its own section; PF6 owns `report.py` skeleton)
New top section **"Idle budget"**: wm CPU at idle with top 20 functions (self/total) per wakeup source; wakeups/s by source with arming call site; memory tree (kernel classes → gauges → heap subsystems → top 20 call sites) with unclassified; retained-vs-live; GPU; profiler self-cost; diff mode `stilra-profile diff A B` for growth. Every row links file:line (symbolized).

## Coordination
- MI keeps `bench-idle` + actual RAM/CPU fixes; profiler-file changes move to PF6/PF7 (MI told). HC (HDR cursor) and WP5F unaffected.
- Both workers base on current main; PF6 merges first if `report.py` conflicts.

## Verification
- Gates: `just gate --changed`; `just lint`; `just test-crates -p stilra-trace -p stilra-sys -p wm -p stilra-app` (exact names via resolver); journeys `profile-gpu` (both renderers) + new `profile-idle`:
  - headless idle 30 s with env on → zip has symbolized CPU samples (0 samples in true idle windows, non-zero during a scripted motion burst, top function named), wakeups by source with arming site, memory tree with unclassified < 15% of wm Pss, top heap call sites with file:line, profiler self-cost row.
  - env off → key: start notification, 30 s capture, saved notification, zip complete; second press stops early.
  - env on → session segments on disk grow and respect the cap; key packages the whole session.
- Overhead check: profiler on vs off at idle (bench-idle): ΔCPU < 0.05%, ΔRSS < 8 MB; motion burst ΔCPU < 5%.
- Owner: build, idle 2 min, press key → lead turns report into a ranked fix list (MB/% per call site) for the next session.
