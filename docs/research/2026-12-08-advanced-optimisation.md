# Advanced optimisation techniques (RAM, CPU, GPU)

Research only, base `c1bd4ed4`. Goal: lower RAM, CPU and GPU cost with no
perceptual change. Techniques already assigned (wallpaper YUV420, R8 glyph
atlas, A8 icon masks, mmap icon caches, `malloc_trim`, hidden-buffer release,
interning, low-precision blur intermediates, direct scanout/MPO, dual Kawase
caching, damage scissor, opaque culling, transient attachments, render-late,
SDF shadows, shm release, occluded frame-callback throttling,
`PR_SET_TIMERSLACK`) are not repeated.

Constraints that shape every entry: no external crates (std plus `wayland-*`),
unsafe only in `libs/platform/sys/`, no new threads, journey tests must prove
the visible result is unchanged.

Already present in tree, so entries below say "extend" rather than "add":
VRR (`packages/wm/wm/src/backend/kms/plan/vrr.rs`), `FB_DAMAGE_CLIPS` property
plumbing (`libs/platform/sys/src/drm/atomic.rs`), single-pixel buffers
(`state/commit.rs`), viewporter (`state/scaled.rs`, `state/scaled/gpu.rs`),
dma-buf feedback (`handlers/surface/linux_dmabuf.rs`), modifier handling
(`backend/kms/scanout/composed.rs`). Paths below are relative to
`packages/wm/wm/src/` unless they start with `libs/` or `packages/`.

## How to verify "no visible difference"

Use one method for every entry:

1. Capture the same journey frame before and after (`just journey --captures`).
2. Compare with a perceptual metric, not equality: per-channel max error ≤ 2/255
   for colour formats and dither, and no banding visible on a 256-step gradient
   capture. For texture compression, use PSNR ≥ 42 dB on luma and a max block
   error check on icon edges. Aras Pranckevičius notes that PSNR alone misses
   block artifacts, so the max-error check is required
   ([Texture Compression in 2020](https://aras-p.info/blog/2020/12/08/Texture-Compression-in-2020/)).
3. Check timing and presentation with the profile frames export
   (`profile/frames/`) and with `just bench` rows for RAM and CPU.

## Ranking

Score = expected gain ÷ effort (H/M/L). Highest first within each owner.

### RAM and startup — agent 5d2722ea

| # | Technique | Gain | Effort | Risk |
|---|-----------|------|--------|------|
| R1 | `MADV_COLD` / `MADV_PAGEOUT` on idle component heaps | H | L | none visible; latency on wake |
| R2 | Release-profile size and RSS audit (`debug=2`, `opt-level`, multicall) | M | L | none |
| R3 | Lazy font face loading plus unload of unused faces | M | L | first-use glyph latency |
| R4 | Fast lossless compressed thumbnail cache (QOI-style) | M | M | none (lossless) |
| R5 | memfd-sealed shared decoded assets across processes | H | M | none |
| R6 | Per-component cgroup `memory.high` | M | L | stalls if set too low |
| R7 | KSM via `PR_SET_MEMORY_MERGE` for identical anonymous assets | L–M | L | CPU for scanning |
| R8 | On-disk precomputed caches and decoded-state snapshots | M | M | stale cache |
| R9 | Per-frame bump arena; SoA plus bit-packed flags | L–M | M | none |
| R10 | Huge pages: keep off for small heaps | L | L | RSS growth if on |

**R1. `MADV_COLD` / `MADV_PAGEOUT` for idle components.** `MADV_COLD` marks
pages inactive so they are reclaimed first under pressure; `MADV_PAGEOUT`
reclaims private pages at once. Android built these for background-app reclaim
and reported about 17% fewer cold starts; ChromeOS reported 18% fewer low-memory
kills from the predecessor
([LWN 790005](https://lwn.net/Articles/790005/),
[patch series](https://lkml.iu.edu/hypermail/linux/kernel/2002.2/04269.html)).
Apply to Files, the image viewer and the portal picker after they are hidden for
a timeout, and to decoded caches in `libs/toolkit/icons/` that were not hit
recently. Only `MADV_COLD` is safe on hot paths; use `MADV_PAGEOUT` only when the
component is hidden. With zswap the pages are compressed instead of written to
disk, so wake cost is a decompress, not disk I/O. Wrapper lives in
`libs/platform/sys/` (`madvise` exists there or is a one-line addition).
Verify: RSS drop in `scripts/bench/bench_components.py`, then a journey that
shows the component again and asserts the first frame within the flow budget.

**R2. Release profile and multicall.** `Cargo.toml` release has `lto="fat"`,
`codegen-units=1` and `panic="abort"` already, which the perf book and
Collabora's measurements name as the main size wins
([perf book](https://nnethercote.github.io/perf-book/build-configuration.html),
[Collabora](https://www.collabora.com/news-and-blog/blog/2020/04/28/reducing-size-rust-gstreamer-plugin/)).
Remaining items: `debug=2` and `strip=false` do not add RSS, because DWARF
sections sit outside `PT_LOAD` segments, but they add page-cache pressure and
install size; split debug info in the Nix package instead. `opt-level="s"` on
cold crates (config parsing, dialogs) can shrink text; `"z"` was larger than the
baseline in one measurement, so measure each crate. A multicall binary lets the
kernel share text pages between wm, panel, wallpaper and portal, since they link
the same `libs/`. It conflicts with "components build, install and run alone",
so it is only an option as an extra `desktop` package output. Verify with
`just size` plus `Pss` from `/proc/<pid>/smaps_rollup`.

**R3. Lazy fonts.** Parse `cmap`, `hmtx` and the outline tables of a face only
on first lookup that needs them; keep only the file mmap until then. Drop faces
not used for a long time (fallback faces for scripts that were shown once).
Subsetting on disk is not needed when the file is mmap'd: untouched pages are
never resident. Applies in `libs/toolkit/font/src/discovery.rs` and `read.rs`.
Verify: journey text captures are identical (same rasteriser) and RSS drops.

**R4. Compressed thumbnail cache.** QOI-like encoding gets 20–50% of raw size
on UI images, at decode speeds of several hundred MB/s on one core, and is about
300 lines of std-only Rust. Use it for retained thumbnails in Files
(`files-ops/src/properties/`) and `libs/facade/app/src/result_artwork.rs`
when they are off screen; decode on scroll-in. Lossless, so frames are equal.
Verify: bit-equal capture, RSS row, scroll journey within budget.

**R5. Sealed memfd sharing.** Decode a shared asset (wallpaper, icon theme
atlas, cursor theme) once, write it to a memfd, seal it with `F_SEAL_WRITE |
F_SEAL_SHRINK | F_SEAL_GROW`, and pass the fd over the existing protocol or
D-Bus. Every reader then maps the same pages; sealing makes it safe to trust
the content without copying. This is how Wayland shm already works, and the
same fd can be imported as a wl_shm pool. Apply in `libs/toolkit/icons/` and
`wm-wallpaper` → wm. Verify with `Pss` across processes.

**R6. cgroup `memory.high` per component.** systemd user units already exist
(`stilra-session.target`). Setting `MemoryHigh=` makes the kernel reclaim from
that component first instead of from the compositor. Pair with R1. Set it above
the measured steady state, never below, or the component stalls.

**R7. KSM.** Since Linux 6.4, `prctl(PR_SET_MEMORY_MERGE)` opts a whole process
in; `/proc/<pid>/ksm_stat` reports the profit
([LWN 953141](https://lwn.net/Articles/953141),
[kernel docs](https://kernel.org/doc/html/latest/admin-guide/mm/ksm.html)).
It only merges anonymous pages and costs scanner CPU, and many distros keep
`ksmd` off. R5 gets the same result without the scanner. Use only as a
measurement tool to find duplicated anonymous memory.

**R8. Precomputed caches.** Store the icon lookup result, font discovery list
and wallpaper scaled to output size on disk, keyed by source mtime and size.
Startup then maps instead of decoding. `stilra-os` has `AtomicWrite`.

**R9. Per-frame arena and SoA.** Reuse one `Vec` per frame for draw lists and
damage rectangles (clear, do not drop). Store per-surface flags as a `u32`
bitset and hot fields (geometry, opacity) in parallel arrays in the scene
(`render/gpu/scene.rs`). Gain is fewer allocations per event; read
[performance](../coding-guidance.md#performance) first.

**R10. Huge pages.** THP on small heaps raises RSS (2 MiB granularity) with no
measurable gain at desktop sizes. Keep `madvise` mode; never `MADV_HUGEPAGE` on
component heaps.

### Vulkan GPU — agent 37b85155

| # | Technique | Gain | Effort | Risk |
|---|-----------|------|--------|------|
| G1 | Extend dma-buf feedback with scanout tranches so clients allocate compressed or scanout-capable buffers | H | M | none |
| G2 | Keep DCC/compressed modifiers on compositor-owned images | M | L | none |
| G3 | Partial present: fill `FB_DAMAGE_CLIPS` for composed frames | M | L | driver bugs with PSR-SU |
| G4 | GPU BC7/BC1/BC4 encode for static wallpaper and icon atlases | H RAM/BW | M–H | block artifacts |
| G5 | 10-bit `A2R10G10B10` instead of fp16 for SDR; fp16 only for HDR | M | L | none |
| G6 | Viewporter and fractional-scale buffers sized to output pixels | M | L | none |
| G7 | Single-pixel buffers for solid fills on planes | L–M | L | none |

**G1. Feedback tranches.** `zwp_linux_dmabuf_feedback_v1` lets the compositor
send a preferred tranche per surface with the scanout flag and the plane's
modifiers. Clients then allocate a buffer the display can scan out, so direct
scanout stops falling back to composition. Extend
`handlers/surface/linux_dmabuf.rs` to send a per-surface tranche when the
surface is a scanout candidate in `backend/kms/plan/`. Verify with the existing
dma-buf feedback fixture in `tests/support/` and the scanout plan trace.

**G2. DCC.** Delta colour compression cuts memory bandwidth on AMD; RADV reports
same or slightly faster performance for displayable DCC, and the modifier
carries a `DCC_RETILE` variant for display
([Mesa MR 9042](https://gitlab.freedesktop.org/mesa/mesa/-/merge_requests/9042),
[kernel thread](https://lore.kernel.org/all/CAP+8YyFcHFF7EvULKBu_DaEA6p0dEC1nSrJ-bWWwXdOkP8VWSg@mail.gmail.com/)).
Do not force `LINEAR` on compositor render targets or blur intermediates; use
`VK_EXT_image_drm_format_modifier` with the plane's advertised list in
`backend/kms/scanout/composed.rs`. No public power numbers exist; measure GPU
memory clock with `stilra_profile` AMD DRM sampling. Lossless, so frames are
equal.

**G3. `FB_DAMAGE_CLIPS`.** The property exists in `drm/atomic.rs`. Fill it with
the frame's damage on every commit. KWin says it helps PSR2 panels and USB or
network displays ([KWin MR 3548](https://invent.kde.org/plasma/kwin/-/merge_requests/3548));
an AMD regression caused missed updates with PSR-SU on 6.2
([drm/amd 2453](https://gitlab.freedesktop.org/drm/amd/-/issues/2453)), so keep
a full-frame fallback and test on hardware (`docs/hardware-test.md`).

**G4. Runtime texture compression.** BC7 at 4×4 blocks is 8 bpp (4× smaller
than RGBA8) and reaches PSNR above 42 dB; BC1 is 4 bpp with visible artifacts
on gradients and alpha edges; BC4 is 4 bpp single channel
([Aras](https://aras-p.info/blog/2020/12/08/Texture-Compression-in-2020/),
[Betsy](https://godotengine.org/article/betsy-gpu-texture-compressor/)).
Encode in a compute shader once at load: BC7 for the wallpaper (static, large,
sampled every frame), BC4 for A8 icon masks. Not BC1 for UI. Gain is VRAM and
sampling bandwidth. Effort is a hand-written compute encoder (no crates);
mode 6 only is a simple BC7 encoder with good quality on photos. Verify with the
PSNR and max-error rule above on the wallpaper capture and on icon edges.
Requires `textureCompressionBC` (all desktop AMD/Intel/NVIDIA).

**G5. Format choice.** fp16 costs 8 bytes per pixel; `A2R10G10B10` costs 4 and
has more precision than 8-bit SDR needs, so blending in it shows no banding.
Use fp16 only when HDR output is on (`render/gpu/hdr.rs`). Use `R8G8B8A8` with
dither for blur and shadow intermediates (already assigned). Verify with a
gradient capture.

**G6. Client buffer sizes.** With fractional scale, clients should render at
`ceil(logical × scale)` and set a viewport destination; the compositor then
samples 1:1 with no rescale pass. Check `state/scaled.rs` keeps 1:1 sampling and
never rescales a buffer whose size already matches. Our own clients
(`libs/facade/app/`) should send viewport destinations and never render at an
integer scale above the output's fractional scale.

**G7. Single-pixel buffers on planes.** Single-pixel buffers are accepted
(`state/commit.rs`). Draw them as a solid quad (no texture sample), and in KMS
consider a solid-fill plane or CRTC background colour where the driver exposes
one. Saves a texture fetch per pixel for dim layers and fullscreen backgrounds.

### wm CPU — agent e1db33ac

| # | Technique | Gain | Effort | Risk |
|---|-----------|------|--------|------|
| C1 | Idle refresh drop via VRR minimum when nothing animates | H power | M | cursor judder if done wrong |
| C2 | Batch eventfd and timerfd wakeups per loop turn | M | L | none |
| C3 | `std::arch` SIMD pixel kernels with runtime ISA dispatch | M | M | none (bit-equal) |
| C4 | Branchless premultiplied blend; skip colour conversion when formats match | M | L | none |
| C5 | `SCHED_IDLE` / `SCHED_BATCH` for background work on existing threads | L–M | L | none |
| C6 | io_uring: skip | — | — | — |

**C1. Idle refresh drop.** With VRR on and no damage, the panel holds the last
frame down to its minimum rate, so the compositor wakes no work at all. KWin
tracks this as a power goal
([KWin issue 148](https://invent.kde.org/plasma/kwin/-/issues/148)); Windows
DRR does the same. Mutter keeps cursor updates at 30 Hz or more. Users have
reported little gain on some laptop panels, so measure with
`scripts/bench/bench_energy_idle.py`. In `backend/kms/plan/vrr.rs` and
`backend/kms/pacing.rs`: enable VRR for the desktop when the output supports it
and the frame is static; raise to full rate on any input or animation. Without
VRR, never change the mode on idle: a modeset blanks the screen.

**C2. Wakeup batching.** Coalesce timers so several deadlines inside one frame
fire in one wakeup, drain eventfds once per loop turn, and read all ready
Wayland messages before dispatching. Count wakeups with
`/proc/<pid>/schedstat` before and after.

**C3. SIMD kernels.** `std::simd` is still nightly-only; `std::arch` x86_64
intrinsics (SSE2 baseline, AVX2 via `is_x86_feature_detected!`) are stable but
unsafe, so they belong in `libs/platform/sys/` ("native pixel kernels" already
live there) behind safe slice APIs. Targets: premultiply, swizzle, YUV→RGB,
box/area scaling in `libs/toolkit/image/`, mask blits in `libs/toolkit/raster/`.
Write scalar code so LLVM autovectorises first (chunks of 8 or 16, no bounds
checks in the inner loop); add intrinsics only where the bench shows a gap.
Verify bit-equal output against the scalar path in a unit test (pure kernel).

**C4. Blend and conversion.** Use `(a * b + 127) / 255` as
`((x + 128) + ((x + 128) >> 8)) >> 8` (exact). Skip alpha blending when source
alpha is 255 for a whole row. Track pixel format end to end so a buffer is not
converted BGRA→RGBA→BGRA between decode, raster and upload.

**C5. Scheduler hints.** Thread counts may not grow, but existing worker threads
(icon worker, Files loader lanes, thumbnail decode) can run as `SCHED_IDLE` or
`SCHED_BATCH`; `stilra-sys` has scheduling controls. Never apply to the
compositor main thread or input path. CPU affinity is not useful on a desktop
and fights the scheduler's energy model; skip.

**C6. io_uring.** Our loop is latency-bound on a few fds, not syscall-bound;
io_uring adds setup cost and a security surface (often disabled by policy) for
no measurable gain at this rate. Keep epoll.

## Not recommended

- BC1 for UI or icons: visible blocks on alpha edges.
- Mode changes for idle refresh without VRR: visible blanking.
- `MADV_HUGEPAGE` on component heaps: RSS grows.
- RGB565 for final composition: banding even with dither on large gradients.
- `MADV_FREE` for released buffers: RSS stays high until pressure (R13).
- LCD subpixel text: triples glyph memory, breaks under transparency (see font hinting).
- Global `target-cpu=x86-64-v3`: breaks older CPUs; use runtime dispatch (C10).

## Round 2: primary sources and new techniques

Round 2 read source at upstream `main`/`master` as of 2026-12-08: Mesa
`src/amd/vulkan/radv_image.c`, amdgpu `amdgpu_dm/amdgpu_dm_plane.c`, KWin
`backends/drm/drm_pipeline.cpp`, `drm_output.cpp`, `plugins/blur/blur.cpp`,
gamescope `Backends/DRMBackend.cpp`, wlroots `types/scene/wlr_scene.c`,
WebRender `picture.rs` and `tile_cache.rs`, SurfaceFlinger
`CompositionEngine/.../planner/Flattener.{h,cpp}`, Chromium
`viz/service/display/overlay_processor_using_strategy.cc`. It also ran 41
targeted searches. A number quoted from a source says so and links it. A
number marked **(est.)** is this document's own estimate and still needs
measuring.

### What upstream code does that we do not

| Source | Behaviour (file) | Our state |
|---|---|---|
| wlroots | Draws a buffer with `BLEND_MODE_NONE` when its opaque region covers the draw; skips every node under a black opaque rect (`wlr_scene.c`) | opaque culling done; per-draw blend-off not checked |
| WebRender | Caches tiles of 1024×512 px; a tile holding one opaque colour becomes `TileSurface::Color` with no texture (`picture.rs`) | no tile cache |
| SurfaceFlinger | Flattens layers idle for 150 ms (`kDefaultActiveLayerTimeout`) into one cached buffer; hole-punch keeps one layer on a plane (`Flattener.h`) | no flattening |
| Chromium viz | Ranks overlay candidates by modelled power gain from damage rate (`power_gain_sort`); removes promoted-overlay damage from primary damage | planner caps at 4 overlays (`render/planes.rs`), no damage-rate ranking |
| KWin | Overlays off in release builds: "amdgpu on some hardware has really slow atomic tests when overlays are involved" (`drm_output.cpp`, `recommendsOverlayUse`) | overlays on; TEST_ONLY per changed config (`backend/kms/scanout/device.rs`) |
| gamescope | Reuses the libliftoff plane allocation between frames (`is_liftoff_caching_enabled`, `DRMBackend.cpp`) | refusals tracked (`scanout.gpu.refused`), no pass/fail cache |
| RADV | No DCC/CMASK fast clear for single-sample images ≤ 512×512, "the cost of the eliminate pass can be higher than the benefit" (`radv_image.c`); DCC off for storage images on GFX9 and older, and for mutable formats without a compatible `VkImageFormatListCreateInfo` | targets use OPTIMAL tiling (`libs/platform/sys/src/vk/target.rs`); no format-list chain found |
| amdgpu DC | Validates DCC against rotation and format (`get_dcc_compression_cap`); separate plane scaling limits for fp16, NV12 and ARGB8888 (`amdgpu_dm_plane.c`) | planner does not model per-format scaling limits |

### Ranking (round 2 merged with round 1)

Score is still gain ÷ effort. New ids: R11+, G8+, C7+. Round-1 ids keep their
meaning; the merged order shows where each now sits.

**RAM and startup (5d2722ea), merged order:** R1, R11, R5, R12, R2, R3, R4,
R6, R8, R9, R14, R7, R10, R13.

| # | Technique | Gain | Effort | Source numbers |
|---|---|---|---|---|
| R11 | Byte-budgeted glyph cache with hash index (replace 256-entry linear LRU) | M RAM, M CPU | L | Skia default 2 MiB / 2048 glyphs |
| R12 | Fewer subpixel glyph phases at large sizes (4 → 2 or 1) | M | L | GTK: subpixel positioning needs several copies per glyph |
| R13 | Keep `MADV_DONTNEED`; do not switch to `MADV_FREE` | — | — | Go and Ruby reverted to DONTNEED |
| R14 | glibc tunables (`MALLOC_ARENA_MAX`) per component, as experiment | L | L | mixed; Ruby saw 1.5× more at 2 |

**Vulkan GPU (37b85155), merged order:** G8, G9, G1, G10, G2, G3, G11, G6, G5,
G12, G7, G4, G13.

| # | Technique | Gain | Effort | Source numbers |
|---|---|---|---|---|
| G8 | Blend off for opaque draws | M | L | wlroots does it per draw |
| G9 | Cache TEST_ONLY results per plane configuration; predict DC refusals | M CPU, H on amdgpu | L | first amdgpu test commit "consistently 1ms+" |
| G10 | Single-colour buffer detection: draw as clear, free texture | M | L | WebRender `TileSurface::Color` |
| G11 | Flatten idle layers under the top changing surface into one cached buffer | H | M | SF 150 ms timeout; WebRender 43 → 8 ms GPU on one page |
| G12 | Half-resolution low-frequency effects (glow, non-SDF shadows) | M | L | Flax: half-res halves resolve time |
| G13 | Damage-rate overlay ranking | L | M | Chromium power-gain model |

**wm CPU (e1db33ac), merged order:** C7, C2, C9, C1, C4, C8, C3, C10, C5, C6,
C11.

| # | Technique | Gain | Effort | Source numbers |
|---|---|---|---|---|
| C7 | No vblank reference while idle so the kernel turns vblank IRQs off | M power | L | amdgpu sets `vblank_disable_immediate` |
| C8 | PGO (then BOLT) for `wm` | M | M | Android rustc: LTO+PGO 19.8%, +BOLT 24.7% |
| C9 | Text measurement cache; client buffer-age partial repaint | L–M | L | Firefox word cache < 3% misses (≤ 4 chars); takumi 27% |
| C10 | AVX2 kernels by runtime dispatch, not global `target-cpu` | L–M | M | uutils +8–29%; pixman AVX2 ≈14% on real traces |
| C11 | Keep FIFO pacing; no MAILBOX; explicit sync as is | — | — | Samsung: MAILBOX power cost "very steep" |

### RAM and startup, round 2 detail

**R11. Glyph cache budget and index.** `GlyphCache` in
`libs/toolkit/font/src/bitmap.rs` keeps a `VecDeque` in most-recent order and
finds a hit with `position()`, so each glyph lookup scans up to
`GLYPH_CACHE = 256` entries (`libs/toolkit/ui/src/text/shaper.rs`). Capacity
counts entries, not bytes, so 256 glyphs at 48 px cost far more than 256 at
11 px. Skia caps its strike cache by bytes, 2 MiB and 2048 entries by default,
and purges by bytes when over
([SkStrikeCache.h](https://skia.googlesource.com/skia/+/main/src/core/SkStrikeCache.h)).
Change: `HashMap<CacheKey, index>` plus an LRU list in a slab, capped by a
byte budget (`retained_bytes` exists). Verify: bit-equal text captures (same
rasteriser), RSS row, CPU bench of a long label list. Gain **(est.)**: lookup
O(256) → O(1); bounded RAM at large scale factors.

**R12. Fewer subpixel phases.** `SUBPIXEL_STEPS = 4` (`bitmap.rs`) keeps up to
four rasterisations of each glyph. GTK notes subpixel positioning needs
several bitmap copies per glyph
([GTK issue 7](https://gitlab.gnome.org/GNOME/gtk/issues/7),
[GTK blog 2024](https://blog.gtk.org/2024/03/07/on-fractional-scales-fonts-and-hinting/)).
Above about 20 device px a ¼-px shift is not visible **(est.)**; use 2 phases,
and 1 above about 40 px. Verify with the ≤ 2/255 rule on a text-heavy capture
at scales 1, 1.5 and 2.

**R13. `MADV_FREE` vs `MADV_DONTNEED`.** jemalloc's author called `MADV_FREE`
"*way* nicer" for allocators, but freed pages still count in RSS until memory
pressure. Go and Ruby went back to `MADV_DONTNEED` for that reason
([Go 28466](https://golang.org/issue/28466),
[Ruby 19122](https://bugs.ruby-lang.org/issues/19122),
[jemalloc-discuss](https://jemalloc.net/mailman/jemalloc-discuss/2011-October/000037.html)).
`libs/platform/sys/src/memory.rs` and `shared_mapping.rs` already use
`MADV_DONTNEED`; keep it so bench RSS stays honest, and add only `MADV_COLD`
(R1).

**R14. glibc tunables.** Heroku suggests `MALLOC_ARENA_MAX=2` as a start
([Heroku](https://devcenter.heroku.com/articles/tuning-glibc-memory-behavior));
a Ruby test used 1.5× more memory at 2 than the default
([Ruby 14759](https://bugs.ruby-lang.org/issues/14759?tab=notes)). Our
components have few threads and so few arenas. Try only through
`GLIBC_TUNABLES` in the systemd units, measured; no code.

**Allocator size classes.** mimalloc shards free lists per 64 KiB page and
size class ([MSR-TR-2019-18](https://www.microsoft.com/en-us/research/publication/mimalloc-free-list-sharding-in-action)).
A std-only `GlobalAlloc` is allowed (one already wraps the system allocator in
`libs/platform/sys/src/allocation_probe.rs`), but writing a full allocator is
large. First pool fixed-size per-frame objects (R9) so glibc sees fewer small
frees. Not ranked.

**mmap'd config.** Config files are a few kB; parse cost is below noise
**(est.)**. Not ranked.

**String-free hot paths.** Use integer ids in input and commit paths and
format strings only when tracing is on; check with the allocation probe.
Folded into R9 and round-1 interning.

**THP.** `max_ptes_none` lets khugepaged fill up to 511 empty small pages to
build one huge page; a kernel bug showed 512× RSS growth in a sparse test
([transhuge docs](https://docs.kernel.org/admin-guide/mm/transhuge.html),
[bug 93111](https://bugzilla.kernel.org/show_bug.cgi?id=93111)). Confirms R10.

**zswap.** About 3.6:1 with zsmalloc per the Arch wiki
([Arch zswap](https://wiki.archlinux.org/title/Zswap)). Pages pushed out by
R1 cost a decompress on wake, not disk I/O.

**cgroup `memory.high`.** Over the limit a group is throttled and reclaimed,
never OOM-killed; a 2023 doc patch says it "simply leads to stalls unless some
external component observes and actions on it"
([LKML](https://lkml.indiana.edu/2306.0/01246.html)). Apply R6 only to
non-interactive components (thumbnail worker, portal), never the panel.

### Vulkan GPU, round 2 detail

**G8. Blend off for opaque draws.** wlroots uses
`WLR_RENDER_BLEND_MODE_NONE` when a buffer is opaque over the drawn area and
premultiplied blending otherwise
([wlr_scene.c](https://gitlab.freedesktop.org/wlroots/wlroots/-/blob/master/types/scene/wlr_scene.c)).
Without blending the GPU skips the destination read **(est.: about ⅓ of colour
traffic for that draw)**. In `render/gpu/compose.rs` and `scene.rs`, use a
no-blend pipeline for draws whose source is XRGB, fully opaque by region, or a
single-pixel buffer with alpha 1, at opacity 1. Bit-equal. Verify capture
equality and GPU time in `profile_jobs.rs`.

**G9. Cache and predict TEST_ONLY.** libliftoff tries assignments by
recursive test commits and prunes on the first failure
([alloc.c](https://sources.debian.org/src/libliftoff/0.5.0-1.1/alloc.c)).
Gamescope saw the first amdgpu test commit "consistently 1ms+"
([drm/amd 1740](https://gitlab.freedesktop.org/drm/amd/-/issues/1740)); KWin
keeps overlays off in release builds for that reason. In
`backend/kms/scanout.rs`, cache pass/fail keyed on (plane, fourcc, modifier,
src and dst size, rotation), cleared on hotplug or modeset. Also skip tests
amdgpu DC will refuse: scaled fp16 beyond its limits, rotated DCC
(`amdgpu_dm_plane.c`). Verify: TEST_ONLY count in the frame trace drops with
the same plane choices.

**G10. Single-colour buffers.** WebRender turns an opaque single-colour tile
into `TileSurface::Color` and frees its texture
([picture.rs](https://github.com/servo/webrender/blob/main/webrender/src/picture.rs)).
For us: a client shm buffer that is one colour (splash screens, blank windows
while loading) can be detected during the upload copy in
`render/gpu/staging.rs`, stored as a colour, and drawn as a solid quad. Saves
the texture and its sampling. Lossless.

**G11. Flatten idle layers.** SurfaceFlinger merges layers unchanged for
150 ms into one cached buffer
([Flattener.h](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/main/services/surfaceflinger/CompositionEngine/include/compositionengine/impl/planner/Flattener.h)).
WebRender picture caching cut one page from 43 ms to 8 ms GPU and scrolling
from about 14 ms to 9 ms
([bug 1436193](https://bugzilla.mozilla.org/show_bug.cgi?id=1436193),
[bug 1494775](https://bugzilla.mozilla.org/show_bug.cgi?id=1494775)), but a
page changing every frame got 10–20% slower
([bug 1518407](https://bugzilla.mozilla.org/show_bug.cgi?id=1518407)). So
flatten only the stack below the topmost changing surface, after an idle
timeout, and drop it on the first change below. Largest win: blurred panels
and menus over a static desktop while a window above them updates. Same cache
can hold overview and dock previews at display size, which avoids
minification of full-size textures without a mip chain: Apple notes 8×8
output from 256×256 touches 25% of texels per pixel
([Metal mipmaps](https://developer.apple.com/documentation/metal/improving-texture-sampling-quality-and-performance-with-mipmaps.md)),
and mipmaps cost about ⅓ more memory
([PowerVR](https://docs.imgtec.com/starter-guides/powervr-architecture/html/topics/rules/do-use-mipmapping.html)).
Verify capture equality and GPU time with a typing journey over a blurred
panel.

**G12. Half-resolution effects.** Glow and soft shadows are low-frequency;
rendering at half size with bilinear upsampling is perceptually equal. A Flax
Engine commit says half-res indirect light "cuts irradiance resolving time in
half"
([Flax](https://git.flaxengine.com/Flax/FlaxEngine/commit/7f403658dfa74b86a7b8acba26c22897651a005a)).
Targets: `libs/toolkit/ui/src/widgets/pulse_glow.rs` and any shadow not yet
SDF. Verify with the ≤ 2/255 rule on shadow edges.

**G13. Damage-rate overlay ranking.** Chromium sorts candidates by modelled
power gain and removes promoted-overlay damage from primary damage
([overlay_processor_using_strategy.cc](https://chromium.googlesource.com/chromium/src/+/refs/heads/main/components/viz/service/display/overlay_processor_using_strategy.cc)).
With `MAX_OVERLAYS = 4` it only matters when more than four surfaces qualify.

**DCC detail (extends G2).** From `radv_image.c`: images ≤ 512×512 get no fast
clear metadata, so small blur levels gain nothing; storage images on GFX9 and
older lose DCC, so a compute blur writing with `imageStore` runs uncompressed
there (prefer fragment passes on those GPUs); `MUTABLE_FORMAT` without a
matching format list disables DCC, so pass `VkImageFormatListCreateInfo`
whenever an image is viewed as both UNORM and SRGB. Mesa reports displayable
DCC as "small speedup or same perf"
([MR 9042](https://gitlab.freedesktop.org/mesa/mesa/-/merge_requests/9042)).
ARM measured about 33% less write bandwidth with AFBC in its Vulkan sample
([AFBC sample](https://docs.vulkan.org/samples/latest/samples/performance/afbc/README.html))
and about 38% with fixed-rate compression
([image compression control](https://docs.vulkan.org/samples/latest/samples/performance/image_compression_control/README.html));
AMD has published no DCC savings.

**MAILBOX vs FIFO.** The compositor presents through KMS, not a swapchain, so
this only touches nested mode and clients. An unthrottled MAILBOX loop "may be
fully utilized, resulting in higher power consumption"
([Samsung](https://developer.samsung.com/sdp/blog/en/2019/07/26/vulkan-mobile-best-practice-how-to-configure-your-vulkan-swapchain)).
Keep frame-callback pacing. No change.

**Explicit sync.** KWin saw "a slight bump in performance"; the main reason is
NVIDIA support
([Xaver's blog](https://planet.kde.org/xavers-blog-2024-04-04-explicit-sync)).
We already import syncobj (`render/gpu/dmabuf.rs`). No further gain.

**Texture streaming.** Games stream mip levels by distance. Desktop analogue:
keep only the visible wallpaper slide resident (done) and decode thumbnails at
grid size (`files-ops/src/properties/`). No new mechanism.

**PSR and partial present.** PSR lets the graphics core idle when the frame is
static; PSR2 adds selective update and needs eDP 1.4
([Intel](https://edc.intel.com/content/www/us/en/design/platforms/core-processor-series-3-datasheet-volume-1-of-2/display-power-savings-technologies/)).
No measured watts found. G3 stands.

### wm CPU, round 2 detail

**C7. No vblank reference while idle.** amdgpu, radeon, nouveau and vc4 set
`vblank_disable_immediate` "to turn off vblank irqs immediately as soon as
drm_vblank_put is requested. This will reduce cpu wakeups"; otherwise the off
delay is 5000 ms
([kernel commit](https://gitlab.freedesktop.org/agd5f/linux/-/commit/3256416ed5c16c3c52e1bccb3e49808f8623c0b2)).
So the compositor must hold no vblank event while nothing is damaged. Check
the standalone vblank scheduling in `backend/kms/pacing.rs` and
`dispatch.rs`. Verify: the amdgpu line in `/proc/interrupts` stays flat on an
idle desktop; wakeups in `scripts/bench/bench_energy_idle.py`.

**C8. PGO and BOLT.** Android measured LTO+PGO at 19.8% and +BOLT at 24.7% on
rustc
([Android blog](https://android-developers.googleblog.com/2023/12/faster-rust-toolchains-for-android.html));
BOLT on rustc's LLVM gave 2–5% cycles
([Kobzol](https://kobzol.github.io/rust/rustc/2023/07/30/optimizing-rust-ci-2023.html)).
Uses rustc's `-Cprofile-generate`/`-Cprofile-use` and `llvm-profdata` from the
Nix toolchain, no crates; profile from `just bench` runs, committed so Nix
builds stay reproducible. Gain on the compositor loop **(est. 5–15%)**.

**C9. Measurement cache and client buffer age.** Labels are cached
(`libs/toolkit/ui/src/text/mod.rs`, `get_or_insert_with`), but `measure`
re-runs font selection and layout every call (`text/shaper.rs`). Firefox's
word cache misses under 3% for words up to 4 chars
([bug 834609](https://bugzilla.mozilla.org/show_bug.cgi?id=834609)); a
takumi change modelled on Blink's shape cache measured 27% faster
([takumi 2185](https://github.com/kane50613/takumi/pull/2185)). Add a small
(style, text) → width cache next to the label cache. Bit-equal. Second part:
buffer age. ARM says partial update can "reduce energy consumption and memory
bandwidth radically" for steady UIs, without numbers
([ARM Mali blog](https://developer.arm.com/community/arm-community-blogs/b/mobile-graphics-and-gaming-blog/posts/mali-performance-3-is-egl_5f00_buffer_5f00_preserved-a-good-thing)).
Our clients draw on the CPU into shm; keep an age per buffer in
`libs/facade/app/` and repaint damage of the last `age` frames instead of the
whole buffer when a buffer is reused. Owner: app facade, not wm.

**C10. ISA dispatch.** uutils built for `x86-64-v3` gained 8–29% per
benchmark
([CodSpeed](https://codspeed.io/uutils/coreutils/branches/xtqqczze%3Ax86-64-v3)).
A global `target-cpu` breaks older CPUs; compile hot kernels in
`libs/platform/sys/` with `#[target_feature(enable = "avx2")]` and pick at
start with `is_x86_feature_detected!`. pixman's AVX2 OVER was 1.55–1.8× SSE2
in microbenchmarks but about 14% in real cairo traces
([pixman 2019](https://lists.freedesktop.org/archives/pixman/2019-March/004847.html)),
so expect the smaller figure on whole frames.

**C11. Present mode and io_uring.** FIFO stays (above). For io_uring, a
one-connection echo test gave 176k vs 169k req/s (≈4%) and a DBMS study
1.06–1.10× ([arXiv 2512.04859](https://arxiv.org/pdf/2512.04859)). Confirms
C6.

**Scene graph layout.** Acton's CppCon 2014 "10×" is a cache-line calculation;
a write-up cites 6.8× measured in another talk
([DOD example](https://alessandrominali.github.io/data_oriented_design_canonical_example.html)).
Our scene holds tens of surfaces and fits in L1/L2 **(est.)**; SoA pays only in
per-pixel or per-glyph loops. Folded into R9.

**Font hinting and LCD cost.** FreeType's bytecode interpreter dominates at
small sizes
([freetype-devel 2022](https://lists.nongnu.org:443/archive/html/freetype-devel/2022-09/msg00007.html));
hinting off made FreeType "much faster" in a 2023 comparison
([freetype-devel 2023](https://lists.nongnu.org:443/archive/html/freetype-devel/2023-08/msg00009.html)).
GTK 4 dropped LCD subpixel AA because compositing lacks component alpha
([GTK blog](https://blog.gtk.org/2024/03/07/on-fractional-scales-fonts-and-hinting/)).
Our rasteriser has neither hinter nor LCD AA, already the cheap choice: LCD AA
would triple glyph memory and break with transparency, rotation and
screenshots. Keep it.

**Scheduler.** SCHED_IDLE gave the foreground more CPU than nice 19
([Barro](https://barro.github.io/2016/02/being-a-good-cpu-neighbor)); a 2026
paper found SCHED_IDLE kept server tail latency most stable at 7.5× lower
background throughput ([arXiv 2611.23655](https://arxiv.org/pdf/2611.23655)).
Confirms C5 for thumbnail and size-walk workers.

### Searched without usable numbers

No measured figures were found for: SurfaceFlinger flattener power, Chromium
overlay prioritisation power, AMD DCC power, Linux VRR idle power, Windows DRR
battery, PSR watts, amdgpu test-commit time beyond drm/amd 1740, or mode-6
BC7 GPU quality beyond hobby projects (lathe PR 113: 4K batch 16–30 ms under
load; Tellusim: 44.85 dB GPU vs 48.53 dB CPU,
[Tellusim](https://tellusim.com/gpu-encoder/)). Each needs our own measurement
before it moves up.
