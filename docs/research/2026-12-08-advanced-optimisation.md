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
