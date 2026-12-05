# Performance

Read before designing or optimizing anything on a hot path: input, protocol dispatch, commit, render, effects, decode, panel/wallpaper drawing, service events, startup. Rules are general; evidence refs (SHA, before -> after) show where each one paid off. Base rules: [phase1 Performance rules](phase1.md#performance-rules). Threads: [ADR 0002](decisions/0002-pixel-worker-threads.md). GPU/zero-copy: [ADR 0003](decisions/0003-zero-copy-and-gpu-renderer.md). Bench: [benchmarks/README](benchmarks/README.md). [code-style.md](code-style.md) wins over brevity: speed comes from algorithms, data layout and skipped work, never from denser code.

## Design checklist (before code; answer in report)

- Data flow: source -> every copy/convert -> destination. Count copies of large data; target one.
- Ownership: one owner and one source of truth per datum; no hand-synced second copy (ed5d6b6).
- Change rate: what changes per frame/event/tick, what stays. Unchanged input costs a lookup, not a rebuild.
- Budget: state the op's cost target in µs at 1080p and 5120x1440 and its share of an 8.33 ms frame.
- Skipping: how the new work is skipped when hidden, unchanged or out of view.
- Memory: peak and retained bytes; who frees each buffer and when.
- Wakeups: idle 0; name the fd or deadline behind every wake.
- Future paths: keep interfaces independent of where data lives (CPU, shm, dmabuf, GPU).

## Do less work

- Skip what is covered or out of view before doing it (opaque culling: a35617a 9.95 -> 1.85 ms/frame; 8e2eaa0).
- Process only what changed; a move or resize touches old + new exposed area (d5e9bcf resize 170 -> 10 µs; embedded capture cursor: each buffer remembers where it got the sprite, so pointer motion re-copies old + new sprite rects, 0.6 / 0.8 µs vs a full sealed copy 101 / 429 µs at 1080p / 5120x1440, `just bench capture`).
- A ring slot's own stale damage is not a reason to fill it: the consumer already saw those frames through other slots. Fill an armed slot only when damage arrived since the last write (any slot); the slot then copies its accumulated rects. Real PipeWire consumer frames after map 3 -> 2, portal CPU 32.0 -> 20.5 µs/frame at 1080p full, 30.7 -> 21.6 at 5120x1440 (`just share-real --bench`; p50/p99 within noise: 103/202 -> 120/153 and 385/495 -> 406/606 µs; flow share-pacing counts copies per real frame).
- Unchanged output produces no updates, no damage, no requests (65b8155 45 -> 0 requests/slide).
- Retain results and redraw only the changed part (panel per-widget damage; cached icons 1306 -> 0.9 µs).
- Keep distinct masks for a control's small set of recurring shapes. A one-entry cache rerasterized the speaker on each volume threshold crossing. Retaining the three variants reduced panel CPU from 125.79 to 58.77 µs/update at 1080p and from 99.19 to 61.48 µs/update at 5120×1440 (`just bench-panel`, base 4a44a14).
- Keep derived caches across events that do not change their inputs: a resize that only changes width must not drop height-keyed masks, shadows and icon rasters. Drawer reopen paint 3167 -> 1741 µs at 1080p and 3424 -> 2059 µs at 5120x1440, key-to-commit 3472 -> 2056 / 3818 -> 2425 µs, PSS after reopen +182 / +220 KiB; popups recreated per hover anchor keep the screen's shapes: paint 225 -> 156 µs at 1080p, 229 -> 160 µs at 5120x1440, move-to-commit 425 -> 354 / 436 -> 356 µs (min of 6 alternated `just bench-panel` runs).
- Cache derived results keyed on every input that affects them, nothing else (378c07e 1305 -> 1.7 µs; shadow cache 13072 -> 0.02 µs). Transient state (focus, hover) stays out of expensive keys (279a406).
- Key text caches by style first, text second, and look up with `&str`: hits allocate nothing. Cache an ellipsized line whole under its full text and width limit; searching the cut by shaping prefixes leaves labels in the cache that are never drawn (`stilra-ui` `Text`; panel switch within noise: drawer paint 1773 -> 1733 µs at 1080p, 2126 -> 2107 µs at 5120x1440, popup paint 168 -> 162 / 166 -> 163 µs, min of 4 alternated `just bench-panel` runs, base 7b16902).
- Optional heavy resources (icon themes, fonts): no startup IO, no IO while drawing. Drawing queues a miss and shows a fallback; the main loop loads one item per idle turn (`Poll::try_wait`, no thread) and repaints only its dependents (panel icons: first frame 96.2 -> 100.3 ms within run noise, idle wakeups 0). Surfaces opened on demand use a configured font file alone; a glyph it lacks must not trigger a system font scan (picker open flow 0.32 -> 0.20 s, debug, min of 3).
- Bound the cost of negative lookups: one `stat` per candidate directory adds up. Search the likely directories (Applications context) fully and the rest only at the exact size; remember misses (icon miss 50 -> 9 ms, panel icon lookup).
- Prefer an index the system already ships over probing, and read it with positioned reads (`read_at`; no mmap, no whole-file load): GTK `icon-theme.cache` answers a missing icon in a few small reads, roots without one memoize which directories exist so a miss stats only real ones, and duplicate data dirs (same inode) are dropped. Dock icon loads 9.17 -> 3.17 ms total at 1080p and 9.07 -> 2.12 ms at 5120x1440 (`just bench-panel` `icon_total`, hicolor only); with Papirus-Dark and Papirus installed (private run, 93 data dirs) the two missing icons cost 10.0 / 9.9 -> 3.0 / 1.6 ms.
- Scan trees by identity, not by path: `canonicalize` costs one `readlink` per path component per entry (18k `readlink` for ~350 fonts under 280 roots). One `stat` per entry gives `(dev, inode)` for dedupe and loop safety; skip the stat for plain files whose name cannot match (`d_type` is free). A cache of a tree stores every directory's `(dev, inode, mtime)` and loads the records after statting only those directories (29 here), never the files. A directory's mtime changes on add, remove and rename of its entries, a replaced symlink or store root changes the inode, and a directory modified within 100 ms of the scan is never cached (same-tick change keeps the mtime). In-place edits of a file are not seen until its directory changes. Panel font discovery warm 64.1 -> 1.5 ms, `readlink` 18169 -> 0, `statx` 1843 -> 301 (`font_scan` example under `strace -c`); panel startup warm 82.5 -> 14.0 ms at 1080p and 85.5 -> 15.3 ms at 5120x1440, cold 103.6 -> 92.7 / 99.6 -> 87.1 ms (`just bench-panel`, min of 6, base 7b169028).
- Build lookup tables, indexes and match rules once at load; keep them across unchanged reloads (d361c64, 10ecadd).
- Reconcile only objects that changed per event (73074b9).
- Limit an effect's input to the area it fills: clamp filter samples to the client region's bounds so its dependency rect excludes neighbours, and compute only the cache-unit columns the region covers (rail blur region, 72 of 128 tile columns, terminal updating one line per frame beside it: 335 -> 4.6 µs/frame at 1080p and 345 -> 10.0 µs at 5120×1440, `scripts/bench-panel-blur`; fading wallpaper behind it, 12 tiles rebuilt per frame: blur build 3.10 -> 1.04 ms at 5120×1440; clamp and columns measured together).
- Fast paths for special content (uniform runs, flat rows) need a size threshold and ~0 cost when they miss (24d8186; 2b2c9e3).
- Resampling: exact integer ratios get their own loop beside the general footprint path (share half-size stream box filter 2093 -> 628 µs at 5120x1440, 514 -> 199 µs at 1080p, `just bench capture` smoke).

- Select frame policy from the surface already chosen for presentation. Fullscreen video, headless, vsync → async hint: median direct-frame preparation and composition 0.44 → 0.60 µs at 1080p and 0.71 → 0.715 µs at 5120×1440; 0 idle wakeups/s throughout (`just bench-tearing`, d410b51).

## Move less data

- Cache pixels already scaled to the final size and premultiplied, and draw them 1:1; resampling per draw is the cost to avoid (32 px icon 33.10 -> 1.03 µs, 64 px 131.37 -> 4.40 µs, `stilra-raster` timings test).
- Reuse matching input storage as the output. Hold it through replacement and rebuild derived pixels only when the output needs them (d707a86, fullscreen video 482 → 26 µs at 1080p and 2366 → 34 µs at 5120×1440, [measurements](benchmarks/2026-12-04-direct-present.json)).
- Write into the final destination; no staging buffer plus full copy (5396d0d client CPU 19.8 -> 5.7 ms/frame; 55960aa, caf8eaf).
- Stream large inputs in rows or chunks; no whole-input intermediates (f523004, bd76d0c).
- Align bulk-copy destinations like the source (4d0bdd4 29 MiB copy 10.11 vs 1.70 ms).
- Batch writes and syscalls; one call per bulk transfer (84e343b).
- Batch only while it does not multiply bytes: widening narrow damage to whole rows to save syscalls lost (9cb8e8e capture typing at 5120x1440, p99 3210 -> 20 µs after reverting).
- Write bulk pixels into shared memory through a mapping, not positioned writes to its file (capture full frame, 1080p 1.01 vs 0.10 ms, 5120x1440 13.0 vs 1.0 ms, [S1 capture bench](benchmarks/README.md)). A peer pool that may shrink is mapped too, with writes under a SIGBUS fault guard (`SharedMapping::guard`): unsealed shm capture 1028 / 11086 -> 2 / 3 µs main thread p50 at 1080p / 5120x1440 (copy now on the worker); static direct-shm PSS 59.2 -> 87.3 MiB at 5120x1440 (mapped client pool).
- Check paced tail latency as well as transfer time. Batching short pitch gaps improved 5120x1440 video import p99 from 4.16 to 3.48 ms, but paced p99 rose from 8.83 to 9.13 ms (a1e3204). Skipping padding and pinning destination pages gave 8.80 ms against an 8.82 ms baseline across seven alternating pairs.
- Never read GPU memory with the CPU (ADR 0003).
- A dmabuf client is not free on the software path: headless fullscreen opaque direct present, shm 23 µs vs udmabuf 3597 µs p50 at 1080p (25 vs 11712 µs at 5120x1440); RADV renderer 2586 / 6369 µs (`scripts/bench-zero-copy`). Zero-copy import must beat these before `--renderer auto` defaults.
- Side consumers (capture, readback) read data where the hot path already put it; never make the hot path write a second copy for them. Disabling frame-image import for a captured window cost display compose 0.2 -> 278 µs at 5120x1440; reading the frame span instead: 0.3 µs (`just bench capture`). A second memory type for another consumer wraps the same pages: udmabuf over the share ring memfd gives DmaBuf at MemFd cost (full damage hop p50 104 vs 87 µs at 1080p, 333 vs 384 µs at 5120x1440; portal CPU 28.5-29.8 µs/frame both; `just share-real --bench`). UDMABUF_CREATE allocates and pins every page at once (1.7 ms per 7 MB, 1.9 ms per 8 MB slot): wrap only for consumers that use DmaBuf, and keep it off the main thread where possible.

## Hold less memory

- Reuse scratch while active and size it to the remaining work when a consumer leaves (87b775a; fb40dde, idle alpha scratch 0.31 -> 0 MiB and retired HDR overlay scratch 28.13 -> 0.02 MiB).
- Bound every cache; report retained bytes (33b57b7 31.5 -> 4.0 MB). Count entries as well as bytes when entries can be empty (icon cache: 128 entries, 4 MiB, least recently used leaves first, misses stored as empty entries; panel PSS 11509 -> 12155 KiB with seven dock icons and the theme index).
- Free large data when its last consumer is done (44933b5 PSS 29 -> 0.8 MiB). Measure resident pages after teardown: dropping heap buffers can retain pages that dropping dedicated mappings returns (778d105, anonymous PSS 28.67 -> 28.57 MiB).
- Prepare large data just before it is needed; no preloading (a5e8134 PSS 57 -> 1 MiB).
- When output preserves input pixels exactly, retain only missing regions and reclaim the shadow after exposure. Drop the compositor's cold source pages after a complete import (3d25804, photo wallpaper and tiled terminal at 5120x1440, 114.9 -> 58.7 MiB PSS).
- Store uniform data compactly; no eager full-size buffers (a662585 PSS 73 -> 47 MiB).
- Size tables by measured bytes and cache fit (d0ef9dd dropped 64 MiB cube; 3cb3c97 172 -> 30 KB).

## Wake less

- Use readiness fds and completion fds in the existing event loop; no polling, no blocking waits on the main thread, no own threads (5ade0c6: GPU copy flow, 0 idle voluntary switches/s at both sizes).
- Side copies of a frame the main thread reuses (capture) run on a background worker over a lease of the frame: the next write revokes it, the copy stops at a band boundary and the newest frame is copied next, protected. Main-thread time per delivered frame, full damage, 1080p / 5120x1440: sealed shm 79 / 418 -> 2 / 3 µs p50, portal stream 190 / 1769 -> 3 / 5 µs; cost moves to latency: real PipeWire compose->consumer at 5120x1440 411 -> 1938 µs p50 (one worker thread instead of the pool; `just bench capture`, `just share-real --bench`, base 21fdf84d).
- Timers: absolute deadlines on a fixed monotonic grid, armed only while work is pending (f8ad845, 7c2dd2d).
- Split an idle-turn job of unknown length into steps of bounded cost with a resumable cursor (about 100 `stat`s, 0.15-0.3 ms); input then waits one step, not the whole job. Longest icon-load stall 19.4 -> 0.32 ms with Papirus (private run; the first resolver build, 2.7 ms, remains one step), bench env 8.67 -> 0.26 ms at 1080p and 8.60 -> 0.19 ms at 5120x1440 (min of 6 alternated runs, `just bench-panel` `icon_stall`).
- Skip redundant syscalls: same timer value, empty flush (c62e835, f512228). Disarm watchdogs when idle (ee9748c).
- Deadline that moves later on every event (keepalive after each frame): re-arm only when it moves earlier; an early fire re-checks and re-arms (1ae8bd75: portal stream timer 1-2 settime calls per frame -> 1 per keepalive interval).
- Retry work a peer refused on a paced deadline, never on the peer's completion or a deadline already past: either loops at 100% CPU (40b62fd2: unread frame 1725 -> 0 empty PipeWire cycles; follower keepalive 71 ms CPU in 92 ms -> under 25 ms).
- Accumulate partial reads; reuse receive buffers across wakes (ccff6cd, 4551290).
- Product timeouts honour `WM_TEST_TIME_SCALE` from the first commit (07f7484 retrofit touched 9 files).

## Compute faster

- Pick the algorithm's complexity first (sweep with live edge list: 2aa4c4a 228 -> 58 µs; the naive version in 85c7c71 needed a fix series).
- Parse key-file indexes in one streaming pass into borrowed `&str` keyed by section, keeping only the needed keys; a generic section list with a linear section lookup per entry is quadratic (300-directory `index.theme`: first icon resolver build 3.10 -> 2.73 ms, PSS -76 KiB, min of 4 alternated runs).
- Reuse existing kernels, pools and caches before writing new ones (5375da2).
- Precompute per row, span or table, not per element per frame (2b2c9e3, c2a1bc3).
- Rasterize vector art once per (source, size, scale) at the target size, never per draw, and never from a larger intermediate (SVG icon at 48 px: 145 µs per file including read, 8509 Papirus icons mean 163 µs, `stilra-svg`).
- Kernels over full frames: SIMD with scalar tail and identical output in the first version (1820b42 16.6 -> 1.35 ms). Shared crates: autovectorizable loops (no unsafe).
- Split SIMD kernels into `#[target_feature]` helpers (rustc rejects `#[inline(always)]` there) and check release asm for leftover calls (f551c3ab identical asm; b167ceb1 6.76 -> 6.72 ns/px).
- Pass hot-kernel inputs as separate arguments; packing them into one struct was rejected (b167ceb1 try: HDR over10 row +5% ns/px).
- Threads only through the stilra-sys pool, only when single-thread SIMD misses budget by measurement, min 16384 px per job (f15899e; 027db3a -> 5f336cf).
- Readability refactors of inner loops: re-time them. Read loop-invariant fields into locals before the loop; do not hide per-element work behind a helper that re-reads them (bbf277e: a progressive JPEG coefficient helper cost 3.5–5 %, so it was folded back inline).
- One-shot heavy work on an event-loop process (PNG encode of a screenshot) runs on a worker thread that wakes the loop with an eventfd; split the data into bands with independent deflate streams (sync-flushed, Adler combined) so scoped threads share it (screenshot, key to file written: 25 ms at 1080p, 51 ms at 5120x1440, `scripts/bench-screenshot`).

## Measure honestly

- Measure in the same slice as the change: timing plus an identical-output check (frame dump or reference).
- Measure subscription updates with a controlled peer, then leave it connected and quiet for the idle sample. Panel volume changes used 90.28 / 108.81 µs CPU per update at 1080p / 5120×1440; idle stayed at 0 wakeups/10 s at both sizes (`just bench-panel`, demo baseline 72e686f).
- Give an always-on surface effect a neighbour scenario (an active window beside it, a changing background), not only its own redraws: the first rail blur passed hover redraws (+1.2 µs) yet cost 335 µs/frame with a terminal beside the rail.
- Bench row with the feature, not later (3f87bff, aca6e7f came after): p50/p99, CPU per frame/event, PSS, idle wakeups, retained bytes, at 1080p and 5120x1440.
- Realistic content (`WM_BENCH_CONTENT` text/ui/photo, partial damage); synthetic results only as labelled extras.
- No benchmark-only tricks; each optimization names the real workload it serves (b33492c revert).
- Quote the general case, not the best case (c2a1bc3 is flat-only).
- On a loaded machine, alternate old and new binaries ≥8 times and compare the minimums; a single run misleads (8d6cf10: one run showed +8 % for glass + shadow, but the new code won 7 of 8 alternated runs).
- Report cost vs target; a miss becomes a leftover with a profile hint.

## Keeping this file current

- Every optimization slice ends by updating this file: add a rule for a new lesson, or add evidence to an existing rule. Same commit series, before the report.
- Write rules generally (what to do and when), then the evidence ref. No feature-specific rules; one rule, one line, merge duplicates.
- Remove or correct a rule when measurement disproves it; cite the disproving commit.
