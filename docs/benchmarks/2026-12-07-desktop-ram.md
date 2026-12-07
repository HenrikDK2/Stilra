# Desktop RAM, December 7, 2026

Base `455ee7ac4`. Timed trials used CPUs 7 and 15 and isolated headless sessions. PSS apportions shared pages across mappings. Private dirty is a subset of PSS and includes private dirty file-backed pages. GPU residency and allocator payloads use separate views that can overlap CPU-visible pages.

## Owner evidence

The December 6 capture `20261206T195632Z-9igzaalc` has 16 samples over 30 seconds. Phase boundaries are unavailable. The December 7 captures with empty procfs samples contribute allocation and timing evidence only.

| Process | First PSS KiB | Peak PSS KiB | Last PSS KiB | First → last USS KiB |
| --- | ---: | ---: | ---: | ---: |
| wm | 350,507 | 475,234 | 462,920 | 329,544 → 364,500 |
| Files | 70,419 | 80,693 | 80,693 | 67,332 → 77,392 |
| wallpaper | 30,484 | 30,484 | 30,482 | 30,460 → 30,460 |
| panel | 16,629 | 16,629 | 16,628 | 16,216 → 16,216 |
| wm-portal | 2,237 | 2,237 | 2,236 | 2,220 → 2,220 |

Private dirty cannot be recovered from this capture. December 7 profiled Files thumbnail caches reached 621,504 and 725,088 bytes in captures `20261207T013408Z-g5no5pek` and `auto-20261207T013644Z-j6rnsuug`. Both have one thumbnail sample. They cannot explain or isolate the December 6 Files growth.

The December 6 report's wm DRM peak was 606.14 MiB. December 7 traces show individual Vulkan allocation peaks of 60.56 MiB swapchain, 60.50 MiB upload staging, 43.75 MiB unattributed surface texture, 35.16 MiB capture ring, 30.28 MiB canvas and 30.00 MiB wallpaper texture. CPU-side tracks include 43.51 MiB software blur backdrops and separate 28.12 MiB peaks for copied wallpaper pixels, decoded images, software canvas and capture staging. Each peak can come from a different frame. Capture and effects caches have separate owners.

## Headless baseline

One process inventory per renderer at 1920×1080 and 5120×1440. Each starts a private greeter, real desktop clients and private service buses. Cells give PSS/private dirty in KiB at 5120×1440 on Vulkan. The interaction column uses five mapped Wayland windows, except where a row names its sampling phase.

| Process | Greeter | Settled session | After interaction | After Files exit |
| --- | ---: | ---: | ---: | ---: |
| wm | 41,534/8,396 | 69,313/37,044 | 98,911/55,160 | 78,817/44,420 |
| Greeter | 94,779/93,028 | exited | — | — |
| Files | — | — | 24,435/14,224 | exited |
| Xwayland, X11 mapped | — | — | 19,523/7,912 | 17,540/7,988 |
| Panel | — | 10,541/7,452 | 13,227/9,876 | 13,232/9,880 |
| xdg-desktop-portal | — | 7,562/2,964 | 8,293/3,592 | 7,909/3,592 |
| WirePlumber | 5,117/2,756 | 4,774/2,756 | 4,759/2,756 | 4,751/2,756 |
| wm-portal | — | 2,281/332 | 2,408/332 | 2,408/332 |
| PipeWire | 2,532/1,132 | 2,217/1,208 | 2,207/1,208 | 2,198/1,208 |
| D-Bus pair | 1,654/872 | 1,808/1,080 | 1,826/1,124 | 1,834/1,148 |
| Lock watcher | — | 1,781/260 | 1,780/260 | 1,780/260 |
| xdg-permission-store | — | 1,501/804 | 1,487/804 | 1,480/804 |
| Wallpaper, static | — | 1,469/344 | 1,468/344 | 1,468/344 |

After thumbnails, Files held 23,644/13,432 KiB, including 7,052 KiB shared memory PSS. Its anonymous PSS grew by 792 KiB through the five-window phase. Panel grew by 2,686 KiB PSS through the same phases. The screenshot editor held 151,599/149,900 KiB while open, with a sampled peak of 177,219/175,520 KiB. The clipboard-only process held 91,394/89,756 KiB while serving the capture. The lock overlay held 61,762/49,940 KiB when visible. At logout, desktop clients exited. The private service buses still held xdg-desktop-portal 8,329/3,592, WirePlumber 4,775/2,756, PipeWire 2,218/1,208, D-Bus 1,870/1,148 and permission store 1,502/804 KiB before the harness stopped them. The two polkit agents denied smaps access. Their RSS of 4,076 and 4,128 KiB is excluded from the ranking.

The software lane at 5120×1440 held wm 65,042/59,652 KiB settled, 102,609/82,572 after five windows and 92,066/71,892 after Files exit. Files reached 24,579/14,368 and panel 13,367/10,000 KiB after five windows. The GPU driver exposed a single main Vulkan DRM client after deduplication by client ID. Its VRAM residency was 72,952 KiB idle, 105,852 after five windows and 104,708 after Files exit, with 2,568 KiB in GTT. At 1080p it held 28,164 KiB VRAM idle and 40,456 after five windows. A separate GPU helper used about 12 KiB VRAM and 2,048 KiB GTT on both renderers.

The fixture covers clipboard and editor capture, portal registration and shortcuts, lock, thumbnails, notifications, calibration and ordinary windows. Owner session phase timing, multi-output and hardware scanout residency, and a live PipeWire share remain unmeasured.

The independent release sweep confirmed a small static wallpaper client at 1,823 KiB narrow and 1,384 KiB wide. It found 101,918/101,914 KiB software/Vulkan after wide clipboard-only screenshot publication. The capture owner took the export path. The effects owner measured 25.23 MiB of unused tiles when blur was disabled, then found that dropping their buffers did not reduce process PSS and increased PSS after restoring blur. That owner is testing compact tile storage.

## Greeter paint bands

The normal greeter raster used a private full-screen `Vec<u32>` alongside Wayland SHM buffers. Sign-in rendering uses reusable narrow bands, preserving logical clip and physical row boundaries. In eight alternating pairs per size and renderer, first-submit latency ends at the client's Wayland roundtrip. Saved visible frames matched in all 32 pairs for the 64-row trial. All 64 sessions authenticated through the private greetd conversation and reaped both processes. Saved-frame capture changes the SHM mapping shares, so compare PSS only within a matched series.

| Output | Greeter PSS, KiB | Private dirty, KiB | First submit p50, ms | First submit p99, ms |
| --- | ---: | ---: | ---: | ---: |
| 1920×1080 software | 24,532.5 → 16,913.5 | 14,752 → 7,132 | 37.6 → 36.5 | 47.28 → 45.37 |
| 1920×1080 Vulkan | 24,533.5 → 16,913.0 | 14,752 → 7,132 | 135.9 → 131.7 | 158.46 → 144.60 |
| 5120×1440 software | 66,037.5 → 38,517.0 | 35,556 → 8,036 | 79.7 → 88.0 | 99.09 → 93.58 |
| 5120×1440 Vulkan | 66,036.5 → 38,517.5 | 35,556 → 8,036 | 226.3 → 197.4 | 245.08 → 241.76 |

The wide software p50 difference was below the 15.42 ms paired noise threshold. The prior 256-row trial saved 6,182/23,680 KiB PSS at narrow/wide software. The 64-row version saves another 1,440/3,840 KiB of raster capacity for those widths. The clip uses contiguous `u32` storage with four bytes per pixel. [Rust layout](https://doc.rust-lang.org/reference/type-layout.html) · [Rust Vec allocation guarantees](https://doc.rust-lang.org/std/vec/struct.Vec.html#guarantees)

A second 32-pair series captured the first visible frame and drove 12 keys after caret idle. All 32 settled frame hashes matched. Wide first-visible p50 was 31.60→29.64 ms on software and 145.82→158.32 ms on Vulkan, with paired differences inside 6.75 and 18.04 ms of noise. Wide software/Vulkan redraw CPU fell 86.97→44.22 and 82.67→48.14 ms per 12 keys. Median wide first redraw fell 7.24→3.77 and 7.10→3.88 ms, and both arms retained two SHM buffers.

Retaining the rendered photo as RGB triplets saved 7,200 KiB private dirty at 5120×1440. At 1920×1080 it added about 5,900 KiB PSS despite reducing the live vector's payload. Layout, allocator capacity and resident pages measure different things. Wide software/Vulkan redraw CPU for 12 keys rose 52.75→98.88 and 49.35→95.91 ms. Median repeat redraw rose 4.22→8.17 and 3.99→8.03 ms. First saved frame stayed within noise, and 31 of 32 settled full frames matched. This representation was discarded. [Rust array layout](https://doc.rust-lang.org/reference/type-layout.html#array-layout) · [Rust Vec shrink implementation](https://doc.rust-lang.org/stable/src/alloc/vec/mod.rs.html)

Retiring the spare released SHM buffer after caret idle saved 8,082/28,768 KiB of SHM PSS at narrow/wide. The next key required one new buffer. First resumed key p50 went from 1.16/1.08 to 5.18/5.43 ms narrow and from 3.23/3.63 to 17.29/17.36 ms wide, software/Vulkan. Repeated keys after that first key stayed near baseline. The trial was discarded for the first-key latency regression. [Wayland buffer release](https://cgit.freedesktop.org/wayland/wayland/tree/protocol/wayland.xml)

Packing the opaque source instead of the rendered backdrop keeps color data available for size changes and removes expansion from key redraws. Across eight alternating pairs per size and renderer, greeter PSS fell 33,268→31,258 KiB at 1920×1080 software and 97,036→89,852 KiB at 5120×1440 software. Vulkan fell 33,273→31,259 and 97,033→89,848 KiB. Wide private dirty fell 66,464→59,260 KiB. Wide VmHWM stayed near 128,600 KiB. Wide first-wallpaper p50 was 169.74→170.42 ms software and 298.53→314.02 ms Vulkan. The Vulkan paired change was 11.6 ms within 35.96 ms of noise. Wide repeated key p50 was 4.94→4.19 ms software and 4.29→4.09 ms Vulkan. One of the 32 original screenshots differed with the real clock enabled. With a fixed private time zone, one follow-up pair in each size and renderer matched. [Rust Vec implementation](https://doc.rust-lang.org/stable/src/alloc/vec/mod.rs.html) · [TZif format](https://www.rfc-editor.org/rfc/rfc9636.html)

## Wallpaper slideshow

The static client retires its decoded raster. A recurring crossfade kept one full opaque image after the compositor owned its buffer. Retaining the immutable encoded file bytes and reconstructing the previous slide avoided rereading an image that could have changed on disk. Two seeded images, eight alternating pairs per size and renderer, and 36 callback-to-commit samples per session covered PPM and JPEG separately.

| Output and format | Settled PSS, KiB | Private dirty, KiB | Sampled peak PSS, KiB | Prepare p50, ms |
| --- | ---: | ---: | ---: | ---: |
| 1920×1080 software PPM | 8,984 → 7,452.5 | 8,480 → 6,464 | 39,323.5 → 35,558.5 | 8.51 → 11.43 |
| 1920×1080 Vulkan PPM | 8,985 → 7,453.5 | 8,480 → 6,464 | 39,322.5 → 39,812 | 8.50 → 12.96 |
| 5120×1440 software PPM | 29,685.5 → 22,975 | 29,180 → 21,992 | 137,615 → 138,110.5 | 23.33 → 38.77 |
| 5120×1440 Vulkan PPM | 29,684.5 → 22,980 | 29,180 → 21,992 | 107,916 → 138,098.5 | 30.37 → 36.76 |
| 1920×1080 software JPEG | 9,006 → 1,616.5 | 8,484 → 616 | 36,561 → 37,328 | 27.57 → 54.56 |
| 1920×1080 Vulkan JPEG | 9,007.5 → 1,616 | 8,484 → 616 | 31,472.5 → 33,254.5 | 27.28 → 56.16 |
| 5120×1440 software JPEG | 29,752 → 2,227.5 | 29,224 → 1,224 | 127,685 → 129,169.5 | 90.37 → 176.11 |
| 5120×1440 Vulkan JPEG | 29,753 → 2,227.5 | 29,224 → 1,224 | 127,687 → 129,175.5 | 88.57 → 180.64 |

First attach and callback-to-commit p99 stayed within paired noise. Median frame intervals ranged from 8.29 to 8.93 ms on base and 8.32 to 8.54 ms on candidate. The JPEG fixture crossed the preparation gate with a second decode per rotation. It also raised software rotation CPU from 84.06 to 103.20 ms narrow. Wide Vulkan PPM increased sampled peak beyond the paired threshold. This representation was discarded. [libjpeg-turbo decoder](https://github.com/libjpeg-turbo/libjpeg-turbo/blob/main/README.md)

The accepted representation stores three color bytes per opaque pixel. It decodes the next slide before expanding the old one and releases the previous raster entirely for zero-duration cuts. The packer reuses the allocation and preserves partial groups of one to three pixels. Packing before decoding the next image raised wide Vulkan PPM peak PSS by 16,568.5 KiB against 16,369.5 KiB of noise. Moving expansion after decoding held paired PPM peak deltas to 546–589 KiB and paired VmHWM deltas to 78–88 KiB. [Rust slice groups](https://doc.rust-lang.org/std/primitive.slice.html) · [Linux process memory counters](https://docs.kernel.org/filesystems/proc.html)

| Output and rotation | Settled PSS, KiB | Private dirty, KiB | Next prepare p50, ms | Callback-to-commit p99, ms |
| --- | ---: | ---: | ---: | ---: |
| 1920×1080 software PPM | 8,979 → 7,522 | 8,480 → 6,460 | 8.30 → 8.60 | 4.12 → 3.96 |
| 1920×1080 Vulkan PPM | 8,978 → 7,521 | 8,480 → 6,460 | 7.99 → 9.00 | 6.20 → 5.46 |
| 5120×1440 software PPM | 29,678 → 23,051 | 29,180 → 21,988 | 28.53 → 24.81 | 21.60 → 20.40 |
| 5120×1440 Vulkan PPM | 29,678 → 23,049 | 29,180 → 21,988 | 22.32 → 23.67 | 19.50 → 20.62 |
| 1920×1080 software JPEG | 9,016 → 7,512 | 8,484 → 6,460 | 26.67 → 26.50 | 3.09 → 5.17 |
| 1920×1080 Vulkan JPEG | 9,014 → 7,514 | 8,482 → 6,460 | 26.69 → 26.69 | 5.27 → 5.43 |
| 5120×1440 software JPEG | 29,759 → 23,084 | 29,224 → 22,028 | 86.11 → 85.41 | 18.15 → 6.05 |
| 5120×1440 Vulkan JPEG | 29,759 → 23,084 | 29,224 → 22,028 | 85.36 → 85.68 | 17.86 → 11.06 |
| 1920×1080 software JPEG cut | 9,019 → 1,418 | 8,484 → 384 | 27.02 → 27.22 | — |
| 1920×1080 Vulkan JPEG cut | 9,018 → 1,418 | 8,484 → 384 | 27.18 → 27.40 | — |
| 5120×1440 software JPEG cut | 29,762 → 1,458 | 29,224 → 424 | 85.71 → 86.77 | — |
| 5120×1440 Vulkan JPEG cut | 29,761 → 1,458 | 29,224 → 424 | 86.19 → 88.04 | — |

Eight alternating pairs per row met the preparation, first-attach, transition onset and rotation CPU gates. Wide cut VmHWM fell 102,032→73,152 KiB software and 102,116→73,152 KiB Vulkan. Wide JPEG blend p50 frame intervals stayed near the 8.33 ms headless period. The isolated wide software PPM repeat measured 119.83→119.89 FPS, 8.314→8.319 ms p50 frame intervals and 18.96→19.10 ms callback-to-commit p99. Its median paired FPS change was −0.32 within 5.99 FPS of noise. Cut runs have one commit per transition.

## Files thumbnail backing

Eight alternating pairs per size and renderer opened a folder with 768 photos, switched from Details to grid, zoomed, returned to Details and left the directory. Every sixteenth photo used a translucent 337×169 source. The candidate kept premultiplied ARGB for any translucency and packed four opaque pixels into three words. The loader moved the original boxed slice into a `Vec` and reused the allocation. The grid and Details paths sampled packed pixels through the same rounded mask and nearest-neighbor coordinates. Drag expanded the selected preview once. The existing logical eviction budget and disk format were preserved. [Rust boxed-slice ownership conversion](https://doc.rust-lang.org/stable/src/alloc/slice.rs.html#481) · [Rust integer and array layout](https://doc.rust-lang.org/reference/type-layout.html)

| Output | Grid PSS, KiB | Grid private dirty, KiB | Zoom PSS, KiB | Sampled peak PSS, KiB |
| --- | ---: | ---: | ---: | ---: |
| 1920×1080 software | 27,404 → 25,517 | 20,194 → 18,340 | 28,906 → 26,902 | 28,907 → 27,669 |
| 1920×1080 Vulkan | 27,448 → 25,540 | 20,208 → 18,348 | 28,917 → 26,912 | 28,932 → 28,622 |
| 5120×1440 software | 69,127 → 61,291 | 51,534 → 43,758 | 73,178 → 65,472 | 74,218 → 81,568 |
| 5120×1440 Vulkan | 69,094 → 61,304 | 51,502 → 43,772 | 73,228 → 65,474 | 77,443 → 81,542 |

Wide grid payload fell from 30,191,616 to 23,121,280 bytes, and zoom fell from 34,076,160 to 26,105,472. Both arms released all cache payload on directory exit. Wide initial Details changed by less than 100 KiB PSS. Four captured phases matched exactly in all 32 valid pairs. The first run crossed a minute boundary in file dates rendered by Details. Setting a fixed modification time corrected the fixture. The separate real drag journey matched the RGB crop on both renderers.

Wide grid paint p99 went from 22.33→21.10 ms software and 21.12→21.04 ms Vulkan. Grid fill was 668.87→670.80 and 646.70→677.01 ms. Wide zoom fill was 464.08→484.03 and 473.73→491.24 ms. Software zoom median paired cost was 23.80 ms, against 21.25 ms of measured noise. Wide grid worker p50 went from 1.63→1.66 and 1.62→1.65 ms, and p99 from 2.63→2.67 and 2.54→2.83 ms. Files has no continuous animation in this workload. Frame paint latency and visible fill are the client guardrails.

Returning to Details after the wide zoom exposed a peak outside the steady-grid savings. Wide software paired peak PSS rose 7,288 KiB against 2,892 KiB of noise. Peak RSS rose 7,352 KiB against 4,146 KiB of noise. Directory-exit PSS moved from 43,399→50,321 KiB with zero live cache bytes, then the process exited. The wide Vulkan paired peak difference was −2,449 KiB inside 12,444 KiB of noise. The peak values are sampled separately from kernel `VmHWM` and from cache size.

Eight isolated wide software pairs reproduced the peak and zoom-fill failures. Peak PSS was 73,512→81,534 KiB, a paired increase of 7,006 KiB against 1,224 KiB of noise. Kernel `VmHWM` at directory exit was 90,192→98,072 KiB, with a paired increase of 7,014 KiB against 600 KiB of noise. Zoom fill was 465.91→493.71 ms, a paired increase of 24.05 ms against 8.48 ms of noise. Zoom PSS still fell from 73,182→65,466 KiB. The packing trial was discarded because it raised peak memory and visible fill latency. The source patch and raw captures remain in `.target/ram-files-packing-trial.patch`, `.target/ram-files-fixed-mtime.jsonl` and `.target/ram-files-wide-peak-repeat.jsonl`.

## Remaining coverage

Four paired greeter checks with two 1281×721 outputs and odd 337×169 photo sources matched full stitched pixels. Both renderers covered opaque input and an alpha-192 pixel path. Login and greeter shutdown completed on each run. Private headless authentication does not measure VM PAM and real scanout.

Panel's owner trace `panel-wrapped-113915.trace.json` attributes 4,473,684 bytes to fonts, the sum of the four installed font files. Its procfs sample stream was empty. Unused OpenType tables sum to 184,579 bytes in those files. That is a payload estimate. A paired test still needs to isolate resident pages and cover first fallback glyph latency, font changes and ellipsis layout before changing font storage. [OpenType file format](https://learn.microsoft.com/en-gb/typography/opentype/spec/otff) · [Rust Arc layout and ownership](https://doc.rust-lang.org/stable/std/sync/struct.Arc.html)

Files still has reproducible zoom-to-Details transient residency. The next measurement can split live tile payload from allocator retention by thread and allocation size across renderer-matched frames. Panel font residency, true scanout, owner phase-resolved private dirty, and the denied polkit measurements remain open at the work loop context limit.

## Verification

The paired captures use fixed release binaries. The initial inventory uses `455ee7ac4`. The refreshed Files comparison uses the unmodified `3006f3205` Files binary and the same compositor and input helpers in both arms. The local main changes after that commit were checked for overlapping product paths. The accepted series recorded 32 greeter band pairs, 32 band first-visible/key pairs, 32 greeter source pairs plus four fixed-clock pairs, and 96 wallpaper pairs plus eight wide software PPM cadence pairs. Raw rows are in `.target/ram-inventory-v3.jsonl`, `.target/ram-greeter-64-{final,visible}.jsonl`, `.target/ram-greeter-source{,-fixed-time}.jsonl`, and `.target/ram-wallpaper-decode-first-{ppm,jpeg,cut,wide-guard}.jsonl`.

Release builds and `just lint` passed, with 12 `stilra-image` doctests. Software and Vulkan passed private `greeter-login`, `greeter-choices`, `lock`, `wallpaper` and `files-trash` journeys in 34.6 s. Baseline `files-trash` passed on both renderers in 24.1 s. The final greeter build took 31.84 s and passed four login and choice journeys in 4.8 s. The compare used renderer-matched drag crops and byte equality. Full `just check` and VM testing were outside the verification run. The slice spanned more than the work loop's default 60 calls because renderer, workload and representation required separate measurements and checks.

Release text sizes for the compared binaries were Files 3,475,361→3,477,929 bytes, wallpaper 1,134,227→1,074,794 bytes and greeter 1,880,011→1,866,902 bytes. These compare whole binaries across their measured revisions and build inputs.

Roadmap records phased CPU and DRM residency, reusable greeter paint bands, packed greeter sources, and packed slideshow frames. Files backing and panel fonts remain open.
