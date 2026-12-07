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
| D-Bus pair | 1,654/872 | 1,808/1,080 | 1,824/1,116 | 1,816/1,116 |
| Lock watcher | — | 1,781/260 | 1,780/260 | 1,780/260 |
| xdg-permission-store | — | 1,501/804 | 1,487/804 | 1,480/804 |
| Wallpaper, static | — | 1,469/344 | 1,468/344 | 1,468/344 |

After thumbnails, Files held 23,644/13,432 KiB, including 7,052 KiB shared memory PSS. Its anonymous PSS grew by 792 KiB through the five-window phase. Panel grew by 2,686 KiB PSS through the same phases. The screenshot editor held 151,599/149,900 KiB while open, with a sampled peak of 177,219/175,520 KiB. The clipboard-only process held 91,394/89,756 KiB while serving the capture. The lock overlay held 61,762/49,940 KiB when visible. At logout, desktop clients exited. The private service buses still held xdg-desktop-portal 8,329/3,592, WirePlumber 4,775/2,756, PipeWire 2,218/1,208, D-Bus 1,870/1,148 and permission store 1,502/804 KiB before the harness stopped them. The two polkit agents denied smaps access. Their RSS of 4,076 and 4,128 KiB is excluded from the ranking.

The software lane at 5120×1440 held wm 65,042/59,652 KiB settled, 102,609/82,572 after five windows and 92,066/71,892 after Files exit. Files reached 24,579/14,368 and panel 13,367/10,000 KiB after five windows. The GPU driver exposed a single main Vulkan DRM client after deduplication by client ID. Its VRAM residency was 72,952 KiB idle, 105,852 after five windows and 104,708 after Files exit, with 2,568 KiB in GTT. At 1080p it held 28,164 KiB VRAM idle and 40,456 after five windows. A separate GPU helper used about 12 KiB VRAM and 2,048 KiB GTT on both renderers.

The fixture covers clipboard and editor capture, portal registration and shortcuts, lock, thumbnails, notifications, calibration and ordinary windows. Owner session phase timing, multi-output and hardware scanout residency, and a live PipeWire share remain unmeasured.
