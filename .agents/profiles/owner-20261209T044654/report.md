# Stilra profile

10.13 s · collector 0.000% of one CPU during sampling

## At a glance
1. WM-1: 2/1015 frames missed with scanout; worst was frame 7588 at 9.44 ms flip. Entry: backend/kms/timing.rs::complete. Class: deadline misses. Fix: Fix the stage named in the cause.
2. client activity 1.0 s: wm main thread 7% CPU; 54% is client-commit SHM ingest for files #158 (pid 414435) (0.86 ms/commit, 46 commits). Entry: handlers/surface/subcompositor.rs::commit; handlers/surface/shm.rs::copy_damage. Class: per-commit CPU copy on the main thread. Fix: Copy only damaged rows, move the copy to a worker, or sample the SHM pool in place.
3. whole capture: files #158 (pid 414435) uploaded in full on 128/151 frames. Entry: render/gpu/damage.rs::upload_damage. Class: full-surface GPU upload instead of damage upload. Fix: Upload only damaged rectangles; the compositor uploads whole surfaces.
4. client activity: .firefox-wrappe #74 (pid 412211) commits 203/s on a 120 Hz display. Entry: handlers/surface/subcompositor.rs::commit; handlers/surface/shm.rs::copy_damage; handlers/surface/commit_timing.rs::schedule_commits. Class: client commit storm. Fix: Pace client commits by frame callbacks; coalesce replaceable commits in the compositor.
5. whole capture: firefox #152 (pid 412211) uploaded in full on 55/55 frames. Entry: render/gpu/damage.rs::upload_damage. Class: full-surface GPU upload instead of damage upload. Fix: Upload only damaged rectangles; the compositor uploads whole surfaces.
6. wallpaper #1: 28 MiB CPU pixel copy and 30 MiB Vulkan texture both retained. Entry: render/gpu/damage.rs::upload_damage. Class: duplicate CPU and GPU copies of one surface. Fix: Drop the CPU pixel copy once the Vulkan texture owns the pixels.
7. files #158: 8 MiB CPU pixel copy and 9 MiB Vulkan texture both retained. Entry: render/gpu/damage.rs::upload_damage. Class: duplicate CPU and GPU copies of one surface. Fix: Drop the CPU pixel copy once the Vulkan texture owns the pixels.
8. .firefox-wrappe (412211) used 10% of a core; split: .firefox-wrappe 10% · .wm-wrapped 10% · .files-wrapped 7% · .thunderbird-wr 1% · .Discord-wrappe 1%. Entry: none mapped. Class: process CPU hot spot. Fix: Profile the named process (record --perf); the split lists every busy process.

## Episodes (main-thread CPU % · frames/s · commits/s · CPU ms | wait ms)
CPU ms is main-thread self time; wait ms (fence, syncobj-wait, repaint-wait) is not CPU.
- 0.0+0.5 s video/game cadence · 2% · 114/s · 460/s · 35 | 461 · top panel #2 (pid 409187) 0.34% core · .firefox-wrappe 64.2%, .wm-wrapped 6.4%, python3.14 0.4%
- 0.5+0.5 s video/game cadence · 3% · 120/s · 418/s · 31 | 458 · top firefox #152 (pid 412211) 0.44% core · .firefox-wrappe 44.8%, .wm-wrapped 8.7%, python3.14 1.6%
- 1.0+1.0 s client activity · 4% · 110/s · 419/s · 82 | 905 · top .firefox-wrappe #74 (pid 412211) 1.44% core · .firefox-wrappe 14.5%, .wm-wrapped 9.6%, wm-portal 0.0%
- 2.0+0.5 s video/game cadence · 1% · 86/s · 220/s · 15 | 483 · top panel #2 (pid 409187) 0.08% core · .firefox-wrappe 6.7%, .wm-wrapped 2.4%, .Discord-wrappe 0.4%
- 2.5+0.5 s client activity · 1% · 104/s · 290/s · 18 | 476 · top .firefox-wrappe #74 (pid 412211) 0.1% core · .wm-wrapped 6.4%, .firefox-wrappe 4.4%, .Discord-wrappe 1.6%
- 3.0+0.5 s focus switching (pointer) · 4% · 118/s · 382/s · 40 | 449 · top firefox #152 (pid 412211) 1.54% core · .wm-wrapped 11.3%, .firefox-wrappe 10.9%, .panel-wrapped 2.0%
- 3.5+0.5 s client activity · 1% · 120/s · 162/s · 26 | 473 · top .firefox-wrappe #74 (pid 412211) 0.07% core · .wm-wrapped 9.1%, .firefox-wrappe 4.7%, .stilra-notify- 2.0%
- 4.0+0.5 s focus switching (pointer) · 4% · 118/s · 446/s · 56 | 435 · top files #158 (pid 414435) 0.91% core · .wm-wrapped 11.3%, .firefox-wrappe 9.6%, .Discord-wrappe 3.6%
- 4.5+1.0 s client activity · 7% · 119/s · 343/s · 82 | 877 · top files #158 (pid 414435) 3.95% core · .files-wrapped 15.0%, .wm-wrapped 13.8%, .firefox-wrappe 3.8%
- 5.5+0.5 s video/game cadence · 1% · 114/s · 72/s · 16 | 482 · top .thunderbird-wr #5 (pid 409228) 0.02% core · .wm-wrapped 6.7%, .panel-wrapped 2.0%, .thunderbird-wr 1.6%
- 6.0+0.5 s client activity · 16% · 118/s · 96/s · 60 | 393 · top files #158 (pid 414435) 9.95% core · .files-wrapped 30.2%, .wm-wrapped 21.1%, wm-portal 0.0%
- 6.5+0.5 s video/game cadence · 12% · 108/s · 80/s · 50 | 418 · top files #158 (pid 414435) 7.15% core · .files-wrapped 29.4%, .wm-wrapped 20.1%, .firefox-wrappe 2.0%
- 7.0+0.5 s video/game cadence · 9% · 120/s · 196/s · 42 | 428 · top files #158 (pid 414435) 5.37% core · .files-wrapped 21.3%, .wm-wrapped 14.0%, .firefox-wrappe 4.4%
- 7.5+1.0 s client activity · 1% · 94/s · 36/s · 33 | 975 · top .firefox-wrappe #74 (pid 412211) 0.01% core · .firefox-wrappe 5.8%, .wm-wrapped 5.0%, .panel-wrapped 2.0%

## Missing evidence
- process exe path → resource sample field `exe` (not recorded by this capture)
- trace event `focus-change`: focus episodes are inferred from delivery-surface changes → needs wm to emit `focus-change` (arg0 previous surface, arg1 new surface, arg2 cause (0 keyboard, 1 pointer, 2 other))
- trace event `window-grab`: move/resize episodes are inferred from pointer drags → needs wm to emit `window-grab` (span: arg0 window id, arg1 mode (0 move, 1 resize), arg2 surface; covers the drag)
- call stacks for the hot span → `stilra-profile record --perf DURATION`
- history before the retained ring tail → raise STILRA_PROFILE_RING_MIB (1-256) or capture sooner after the event
- frame evidence partial (producer loss or unknown loss counters) → capture with a presenting output and loss-free ring

## Findings
- WM-1: 1/1015 frames missed with fence; worst was frame 7662 at 16.60 ms fence
- WM-1: 2/1015 frames missed with scanout; worst was frame 7588 at 9.44 ms flip
- blur is 69% of compose time on WM-1 (median share across 10 frames at or above compose p99)
- Frame evidence partial: producer loss or unknown loss counters.

Capture trigger: Profile dump shortcut
- Compositor ring overwrote 317,270 events. Rates cover retained presents.

## Session
- renderer · vulkan
- gpu · AMD Radeon RX 7900 XTX (RADV NAVI31)
- config · /home/henrik/.config/stilra/config.managed
- version · 1
- git_rev · a80f58c6a538e62e9de8fb16d133131e2b784436
- wayland_display · wayland-stilra-409110
- os_release · 7.3.8-cachyos-lto
- Ring · 317270 overwritten events
- WM-1 · 5120×1440 · 119.97 Hz · scale 1.15

## Presentation cadence
- WM-1 · 1014 observed presents · 100.14 frames/s over capture · 119.97 Hz refresh · 100.17 frames/s in retained tail
- Retained main-loop tail after overwrite · 10.12 s
- No repaint request 1.099 s · blocked on pending flip/vblank 4.206 s · waiting for repaint timer 3.965 s

## Pacing
- Demand · wake p50 0.01 ms · p99 0.29 ms · compose p50 0.24 ms · p99 1.41 ms · gpu p50 0.16 ms · p99 2.18 ms · vblank margin p50 3.96 ms · p99 5.89 ms
- Lead chosen p50 4.78 ms · p99 5.83 ms · demand p50 0.41 ms · p99 2.88 ms · headroom p50 3.94 ms · p99 5.51 ms · demand over lead in 6/900 frames
- GPU slack (fence signal to flip) p50 4.03 ms · p99 5.91 ms · commit return to page flip p50 4.01 ms · p99 6.47 ms
- GPU frames/s · full 94.1 (953) · cursor-only 6.0 (61) · during pointer motion 116.3 (full 105.3, cursor-only 11.0) over 5.53 s of motion

## Frames (p50/p95/p99/max in ms)
- WM-1 · 1015 frames · 3 misses (scanout 2, fence 1)
  · frame 0.23/0.77/1.77/6.26 · input→photon 9.68/23.10/131.39/131.39 · commit→photon 8.61/10.80/16.92/19.65
  · blur 0.01/0.17/0.82/4.32 · commit_ready 0.00/0.02/0.19/0.89 · compose 0.23/0.77/1.77/6.26 · damage 0.00/0.03/0.04/0.06 · feedback 0.00/0.00/0.01/0.01 · fence 0.17/0.66/2.18/16.60 · flip 3.97/5.97/6.46/9.44 · flip_event 0.43/1.19/13.59/13.59 · gpu 0.06/0.51/0.77/2.53 · icc 0.00/0.00/0.00/0.00 · record 0.03/0.10/0.15/0.44 · submit 0.10/0.14/0.18/1.00 · timer_late 0.01/0.01/0.29/2.03 · upload 0.07/0.51/0.69/1.71

## Why frames missed

### WM-1

34 missed vblanks across 1015 frames.
WM CPU IDs [1, 2, 5, 7, 14, 15]. Linux scheduler policies [2] (2 = SCHED_RR).
WM latency grants rtkit-round-robin.

| Primary cause | Count | Vblank misses | Share | Oldest surfaces (frames) | Longest spans (frame) |
|---|---:|---:|---:|---|---|
| stale-content | 656 | 0 | 94.7% | 74 (359), 2 (108), 149 (92) | stale-content 17.75 ms (7589), stale-content 17.02 ms (7810), stale-content 16.95 ms (7467) |
| client-late | 16 | 16 | 2.3% | 158 (4), 152 (3), 11 (3) | client deadline overrun 117.83 ms (7472), client deadline overrun 38.51 ms (7809), client deadline overrun 10.83 ms (8254) |
| kms-submit-late | 13 | 13 | 1.9% | 158 (9), 74 (2), 138 (1) | kms-submit-late 5.31 ms (8079), kms-submit-late 3.81 ms (7755), kms-submit-late 3.81 ms (7997) |
| commit-schedule | 2 | 0 | 0.3% | 128 (1), 74 (1) | commit-schedule 2.20 ms (7898), commit-schedule 1.33 ms (7663) |
| deadline-plan | 2 | 2 | 0.3% | 74 (1) | repaint wake delay 3.97 ms (8118), repaint wake delay 2.03 ms (8450) |
| gpu | 2 | 1 | 0.3% | 158 (1), 2 (1) | GPU submit to done 16.61 ms (7662), GPU vblank overrun 13.56 ms (7662), GPU submit to done 1.40 ms (7588) |
| wm-cpu | 2 | 2 | 0.3% | 2 (1), 158 (1) | compose CPU 6.31 ms (7471), compose CPU 5.03 ms (7896) |

| Stage | Count | p50 ms | p99 ms | Max ms |
|---|---:|---:|---:|---:|
| GPU submit to done | 954 | 0.173 | 2.187 | 16.609 |
| GPU vblank overrun | 954 | 0.000 | 0.000 | 13.561 |
| KMS commit | 1015 | 0.020 | 0.027 | 0.047 |
| client deadline overrun | 828 | 0.000 | 0.297 | 117.830 |
| commit apply span | 828 | 0.000 | 5.842 | 15.048 |
| commit-schedule | 2 | 1.334 | 2.199 | 2.199 |
| compose CPU | 954 | 0.238 | 1.849 | 6.309 |
| flip event delivery | 1014 | 0.000 | 0.429 | 13.592 |
| input to flip | 40 | 9.679 | 131.393 | 131.393 |
| kms-submit-late | 13 | 2.588 | 5.309 | 5.309 |
| repaint wake delay | 1015 | 0.008 | 1.707 | 3.972 |
| runnable off CPU | 954 | 0.000 | 0.007 | 0.014 |
| stale-content | 656 | 8.652 | 13.438 | 17.753 |
| vblank overrun | 1014 | 0.000 | 1.012 | 9.348 |

## Worst frames
- WM-1 #7662 · 2.24 ms · fence · stages ms [compose 2.24, damage 0.00, blur 1.93, icc 0.00, upload 0.11, record 0.06, submit 0.14, fence 16.60, flip 3.01, flip_event 13.59, feedback 0.00, commit_ready 0.16, timer_late 0.34, gpu 0.25] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7588 · 3.86 ms · scanout · stages ms [compose 3.86, damage 0.01, blur 2.99, icc 0.00, upload 0.56, record 0.11, submit 0.20, fence 1.40, flip 9.44, feedback 0.00, commit_ready 0.15, timer_late 0.01, gpu 0.88] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #8137 · 1.04 ms · scanout · stages ms [compose 1.04, damage 0.00, blur 0.33, icc 0.00, upload 0.53, record 0.04, submit 0.14, fence 0.44, flip 9.24, feedback 0.00, commit_ready 0.16, timer_late 0.01, gpu 0.37] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7471 · 6.26 ms · no classified miss · stages ms [compose 6.26, damage 0.01, blur 4.32, icc 0.00, upload 1.49, record 0.14, submit 0.30, fence 3.17, flip 5.98, feedback 0.01, commit_ready 0.23, timer_late 0.01, gpu 2.53] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7896 · 4.97 ms · no classified miss · stages ms [compose 4.97, damage 0.02, blur 2.87, icc 0.00, upload 1.67, record 0.21, submit 0.21, fence 1.75, flip 7.99, feedback 0.00, commit_ready 0.00, timer_late 0.01, gpu 1.16] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7809 · 2.84 ms · no classified miss · stages ms [compose 2.84, damage 0.01, blur 1.84, icc 0.00, upload 0.74, record 0.07, submit 0.18, fence 1.23, flip 7.69, feedback 0.00, commit_ready 0.16, timer_late 0.01, gpu 0.85] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7556 · 2.68 ms · no classified miss · stages ms [compose 2.68, damage 0.01, blur 1.97, icc 0.00, upload 0.50, record 0.06, submit 0.15, fence 1.82, flip 2.53, feedback 0.00, commit_ready 0.19, timer_late 0.01, gpu 0.35] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7895 · 2.15 ms · no classified miss · stages ms [compose 2.15, damage 0.01, blur 1.73, icc 0.00, upload 0.18, record 0.09, submit 0.15, fence 2.49, flip 1.29, flip_event 1.19, feedback 0.00, commit_ready 0.15, gpu 0.48] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7557 · 1.96 ms · no classified miss · stages ms [compose 1.96, damage 0.02, blur 0.06, icc 0.00, upload 1.71, record 0.05, submit 0.13, fence 0.86, flip 3.40, feedback 0.00, commit_ready 0.78, timer_late 0.01, gpu 0.77] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7897 · 1.88 ms · no classified miss · stages ms [compose 1.88, damage 0.05, blur 0.90, icc 0.00, upload 0.69, record 0.09, submit 0.19, fence 1.22, flip 3.11, feedback 0.00, commit_ready 0.28, gpu 1.14] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7899 · 1.77 ms · no classified miss · stages ms [compose 1.77, damage 0.03, blur 1.39, icc 0.00, upload 0.16, record 0.06, submit 0.14, fence 0.67, flip 4.34, feedback 0.01, commit_ready 0.17, timer_late 0.01, gpu 0.52] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7782 · 1.34 ms · no classified miss · stages ms [compose 1.34, damage 0.00, blur 0.40, icc 0.00, upload 0.71, record 0.11, submit 0.11, fence 0.34, flip 2.65, feedback 0.00, commit_ready 0.00, timer_late 0.01, gpu 0.28] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7589 · 1.31 ms · no classified miss · stages ms [compose 1.31, damage 0.03, blur 0.21, icc 0.00, upload 0.89, record 0.05, submit 0.16, fence 0.91, flip 4.78, feedback 0.00, commit_ready 0.71, timer_late 0.01, gpu 0.82] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #8001 · 1.26 ms · no classified miss · stages ms [compose 1.26, damage 0.00, blur 0.65, icc 0.00, upload 0.42, record 0.05, submit 0.14, fence 0.64, flip 3.28, feedback 0.01, commit_ready 0.14, timer_late 0.01, gpu 0.45] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7898 · 1.19 ms · no classified miss · stages ms [compose 1.19, damage 0.03, blur 0.31, icc 0.00, upload 0.50, record 0.22, submit 0.15, fence 0.76, flip 4.69, feedback 0.00, commit_ready 0.03, timer_late 0.27, gpu 0.69] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7587 · 1.13 ms · no classified miss · stages ms [compose 1.13, damage 0.00, blur 0.01, icc 0.00, upload 0.09, record 0.03, submit 1.00, fence 0.66, flip 4.25, flip_event 0.03, feedback 0.00, commit_ready 0.00, timer_late 0.01, gpu 0.03] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #8002 · 1.09 ms · no classified miss · stages ms [compose 1.09, damage 0.00, blur 0.29, icc 0.00, upload 0.43, record 0.20, submit 0.16, fence 0.54, flip 3.36, feedback 0.00, commit_ready 0.00, timer_late 0.01, gpu 0.38] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7901 · 1.08 ms · no classified miss · stages ms [compose 1.08, damage 0.02, blur 0.82, icc 0.00, upload 0.06, record 0.06, submit 0.14, fence 0.59, flip 5.02, feedback 0.00, commit_ready 0.00, timer_late 0.01, gpu 0.49] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7663 · 1.04 ms · no classified miss · stages ms [compose 1.04, damage 0.01, blur 0.08, icc 0.00, upload 0.73, record 0.09, submit 0.13, fence 0.84, flip 1.96, feedback 0.00, commit_ready 0.89, gpu 0.74] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149
- WM-1 #7810 · 1.03 ms · no classified miss · stages ms [compose 1.03, damage 0.03, blur 0.08, icc 0.00, upload 0.75, record 0.07, submit 0.13, fence 1.04, flip 6.10, feedback 0.00, commit_ready 0.18, timer_late 0.01, gpu 0.65] · surfaces wallpaper #1, panel #2, discord #11, thunderbird #13, ? #5, steam #19, firefox #77, ? #74, Alacritty #123, Alacritty #126, Alacritty #128, Alacritty #130, Alacritty #132, Alacritty #136, Alacritty #138, Alacritty #140, Alacritty #142, io.github.Faugus.faugus-launcher #145, firefox #152, ? #149

## Processes
- .firefox-wrappe (412211) · CPU 10.50% · wake proxy 2326.30/s · run queue — · peak PSS/USS/RSS 0.00/—/771.38 MiB · GPU 59.25 ms / 18.02 MiB
- .wm-wrapped (409144) · CPU 9.90% · wake proxy 994.20/s · run queue — · peak PSS/USS/RSS 219.17/—/257.48 MiB · GPU 236.34 ms / 55.93 MiB
- .files-wrapped (414435) · CPU 6.82% · wake proxy 238.24/s · run queue — · peak PSS/USS/RSS 160.71/—/168.45 MiB · GPU — / —
- python3.14 (414363) · CPU 0.80% · wake proxy 1004.80/s · run queue — · peak PSS/USS/RSS 0.00/—/160.16 MiB · GPU — / —
- .thunderbird-wr (409228) · CPU 0.57% · wake proxy 240.43/s · run queue — · peak PSS/USS/RSS 0.00/—/525.12 MiB · GPU 9.60 ms / 10.02 MiB
- .Discord-wrappe (409250) · CPU 0.53% · wake proxy 102.11/s · run queue — · peak PSS/USS/RSS 0.00/—/251.88 MiB · GPU — / 2.00 MiB
- .panel-wrapped (409187) · CPU 0.40% · wake proxy 181.70/s · run queue — · peak PSS/USS/RSS 22.19/—/25.33 MiB · GPU — / —
- .stilra-notify- (409186) · CPU 0.20% · wake proxy 156.60/s · run queue — · peak PSS/USS/RSS 2.49/—/4.73 MiB · GPU — / —
- steamwebhelper (410953) · CPU 0.14% · wake proxy 120.71/s · run queue — · peak PSS/USS/RSS 0.00/—/561.39 MiB · GPU — / —
- wm-portal (409199) · CPU 0.00% · wake proxy 0.60/s · run queue — · peak PSS/USS/RSS 2.42/—/4.69 MiB · GPU — / —
- wallpaper (409185) · CPU 0.00% · wake proxy 0.00/s · run queue — · peak PSS/USS/RSS 22.63/—/24.87 MiB · GPU — / —
- alacritty (414317) · CPU — · wake proxy — · run queue — · peak PSS/USS/RSS 0.00/—/0.00 MiB · GPU — / —
- alacritty (414185) · CPU 0.00% · wake proxy 923.01/s · run queue — · peak PSS/USS/RSS 0.00/—/143.68 MiB · GPU — / —
- alacritty (414205) · CPU 0.00% · wake proxy 486.67/s · run queue — · peak PSS/USS/RSS 0.00/—/139.05 MiB · GPU — / —
- alacritty (414286) · CPU 0.00% · wake proxy 2578.00/s · run queue — · peak PSS/USS/RSS 0.00/—/142.97 MiB · GPU — / —

## Memory

Peak PSS and change from first to last observation.
- Mapping attribution unavailable for this capture.

Largest resident sources by process

Tracked allocations (may overlap PSS and DRM totals)
- .wm-wrapped (409144) · Profiler rings resident · 84.00 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Vulkan swapchain · 5120×1440 · 60.56 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Vulkan canvas · 5120×1440 · 30.28 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Surface Vulkan texture · wallpaper #1 · 30.00 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Capture HDR scratch · 28.12 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Surface pixel copy · wallpaper #1 · 28.12 MiB peak · +0.00 MiB
- wallpaper (409185) · Wallpaper packed pixels · #62 · 21.09 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Software blur backdrops · 5120×1440 · 16.53 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Surface pixel copy · discord #11 · 13.79 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Surface Vulkan texture · files #158 · 8.75 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Surface pixel copy · files #158 · 7.58 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Surface Vulkan texture · thunderbird #13 · 3.38 MiB peak · +0.00 MiB

DRM client memory by region (resident when available)
- .wm-wrapped (409144) · DRM gtt · 55.93 MiB peak · -1.39 MiB
- .firefox-wrappe (412211) · DRM gtt · 18.02 MiB peak · +0.00 MiB
- .thunderbird-wr (409228) · DRM gtt · 10.02 MiB peak · +0.00 MiB
- .Discord-wrappe (409250) · DRM gtt · 2.00 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · DRM cpu · 0.00 MiB peak · +0.00 MiB
- .thunderbird-wr (409228) · DRM cpu · 0.00 MiB peak · +0.00 MiB
- .Discord-wrappe (409250) · DRM cpu · 0.00 MiB peak · +0.00 MiB
- .firefox-wrappe (412211) · DRM cpu · 0.00 MiB peak · +0.00 MiB

Profiler ring storage
- .wm-wrapped (409144) · Profiler rings reserved · 120.00 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Profiler ring entries · 72.09 MiB peak · +0.00 MiB
- .files-wrapped (414435) · Profiler rings reserved · 15.00 MiB peak · +0.00 MiB
- .panel-wrapped (409187) · Profiler rings reserved · 15.00 MiB peak · +0.00 MiB
- .stilra-notify- (409186) · Profiler rings reserved · 15.00 MiB peak · +0.00 MiB
- wallpaper (409185) · Profiler rings reserved · 15.00 MiB peak · +0.00 MiB
- wm-portal (409199) · Profiler rings reserved · 15.00 MiB peak · +0.00 MiB
- .files-wrapped (414435) · Profiler ring entries · 0.01 MiB peak · +0.00 MiB
- .panel-wrapped (409187) · Profiler ring entries · 0.00 MiB peak · +0.00 MiB
- wallpaper (409185) · Profiler ring entries · 0.00 MiB peak · +0.00 MiB
- .stilra-notify- (409186) · Profiler ring entries · 0.00 MiB peak · +0.00 MiB
- wm-portal (409199) · Profiler ring entries · 0.00 MiB peak · +0.00 MiB

Vulkan heap estimates
- .wm-wrapped (409144) · Vulkan heap budget · heap 0 · 22952.56 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Vulkan heap budget · heap 1 · 11736.96 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Vulkan heap usage · heap 0 · 259.28 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Vulkan heap budget · heap 2 · 94.38 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Vulkan heap usage · heap 1 · 39.13 MiB peak · +0.00 MiB
- .wm-wrapped (409144) · Vulkan heap usage · heap 2 · 1.62 MiB peak · +0.00 MiB

## Wakeup sources
- wm (409144) · wayland clients · 235.9/s · 22864 total · handler 1317.7 ms total, p50 <32 µs, p99 <2048 µs
- wm (409144) · evdev: Logitech PRO X 2 · 212.7/s · 19822 total · handler 123.4 ms total, p50 <4 µs, p99 <16 µs
- wm (409144) · drm flip events · 100.6/s · 13422 total · handler 76.7 ms total, p50 <8 µs, p99 <16 µs
- wm (409144) · gpu complete · 85.9/s · 8318 total · handler 163.1 ms total, p50 <16 µs, p99 <32 µs
- wm (409144) · repaint timer · 81.1/s · 8271 total · handler 29.6 ms total, p50 <4 µs, p99 <8 µs
- .panel-wrapped (409187) · wayland connection · 77.6/s · 5224 total
- .files-wrapped (414435) · wayland connection · 67.2/s · 2151 total
- .files-wrapped (414435) · token 4 · 64.0/s · 2048 total
- .stilra-notify-wrapped (409186) · wayland connection · 51.2/s · 1860 total
- wm (409144) · xwayland wire · 1.8/s · 288 total · handler 0.0 ms total, p50 <0 µs, p99 <8 µs
- wm (409144) · idle timer · 1.1/s · 111 total · handler 0.4 ms total, p50 <4 µs, p99 <16 µs
- wm-portal (409199) · token 1 · 0.7/s · 59 total

## Surface identities
- #1 · — · layer:wallpaper · wallpaper pid 409185
- #2 · — · layer:panel · .panel-wrapped pid 409187
- #3 · — · other · thunderbird pid 409228
- #4 · — · other · thunderbird pid 409228
- #7 · — · other · .Discord-wrapped pid 409250
- #8 · — · other · .Discord-wrapped pid 409250
- #9 · — · other · .Discord-wrapped pid 409250
- #10 · — · other · — pid —
- #11 · discord · toplevel · .Discord-wrapped pid 409250
- #13 · thunderbird · toplevel · thunderbird pid 409228
- #5 · — · subsurface · thunderbird pid 409228
- #14 · — · subsurface · thunderbird pid 409228
- #19 · steam · other · — pid 410953
- #70 · — · other · firefox pid 412211
- #71 · — · other · firefox pid 412211
- #77 · firefox · toplevel · firefox pid 412211
- #74 · — · subsurface · firefox pid 412211
- #78 · — · subsurface · firefox pid 412211
- #79 · — · other · firefox pid 412211
- #80 · — · other · firefox pid 412211
- #81 · — · other · firefox pid 412211
- #82 · — · other · firefox pid 412211
- #121 · — · other · firefox pid 412211
- #122 · — · other · alacritty pid 413350

## Memory snapshot
- wm heap · RSS 258720 KiB · anon PSS 208456 KiB
- Surface #1 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 60948480 B counted in several categories
- Surface #2 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 1264512 B counted in several categories
- Surface #13 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 3538944 B counted in several categories
- Surface #19 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 2319740 B counted in several categories
- Surface #77 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 3538944 B counted in several categories
- Surface #152 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 3538944 B counted in several categories
- Surface #154 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 2325568 B counted in several categories
- Surface #158 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 17127768 B counted in several categories

## Profiler overhead
- Resource sampler · 4 Hz · 0.6425% of one core · 898560 B resident
- Trace rings · 125827944 B reserved · 88080344 B resident · 75587688 B used (60% of reserved) · 317270 overwritten
- Dump blocked the compositor loop 7.659 ms
Per process:
- .files-wrapped (414435) · rings 15727360 B reserved / 45056 B resident / 8448 B occupied · sampler 4 Hz 0.000% of one core
- .panel-wrapped (409187) · rings 15727360 B reserved / 22528 B resident / 4048 B occupied · sampler 4 Hz 0.000% of one core
- .stilra-notify-wrapped (409186) · rings 15727360 B reserved / 22528 B resident / 968 B occupied · sampler 4 Hz 0.000% of one core
- wallpaper (409185) · rings 15727360 B reserved / 45056 B resident / 1672 B occupied · sampler 4 Hz 0.000% of one core
- wm-portal (409199) · rings 15727360 B reserved / 22528 B resident / 968 B occupied · sampler 4 Hz 0.000% of one core
- wm (409144) · rings 125827944 B reserved / 88080344 B resident / 75587688 B occupied · sampler 4 Hz 0.642% of one core (heavy 5410 µs/tick, light 28 µs/tick)

## Commit rate and wakes

- 231 commits/s vs 965 loop wakes/s · 7970 of 9770 wakes carried no client commit (frame, GPU, timer or input wakes)
- Wakes by token: evdev input device (slot 0) (18014398509481984) 398/s, wayland clients (2) 243/s, drm flip events (6) 107/s, repaint timer (7) 95/s, wayland client or backend fd (1152921504606846978) 94/s

| Surface | pid | Commits/s | Wakes | Commits/wake | Applied | Coalesced | Buffer | Fenced | Subsurface (sync) | Held |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- | ---: | ---: | ---: |
| ? #74 | 412211 | 104.0 | 1016 | 1.04 | 1053 | 0 | dmabuf 365/none 688 | 0 | 1053 (0) | 0 |
| ? #149 | 412211 | 66.9 | 626 | 1.08 | 677 | 0 | dmabuf 271/none 406 | 0 | 673 (0) | 0 |
| files #158 | 414435 | 15.0 | 152 | 1.00 | 152 | 0 | none 1/shm 151 | 0 | 0 (0) | 0 |
| ? #5 | 409228 | 14.1 | 132 | 1.08 | 143 | 0 | dmabuf 55/none 88 | 0 | 143 (0) | 0 |
| panel #2 | 409187 | 12.6 | 127 | 1.01 | 128 | 0 | shm 128 | 0 | 0 (0) | 0 |
| firefox #152 | 412211 | 5.9 | 60 | 1.00 | 60 | 0 | none 5/shm 55 | 0 | 0 (0) | 0 |
| discord #11 | 409250 | 3.0 | 30 | 1.00 | 30 | 0 | dmabuf 25/none 5 | 25 | 0 (0) | 0 |
| io.github.Faugus.faugus-launcher #145 | 414363 | 2.4 | 24 | 1.00 | 24 | 0 | dmabuf 24 | 24 | 0 (0) | 0 |
| files #154 | 414435 | 0.9 | 9 | 1.00 | 9 | 0 | none 1/shm 8 | 0 | 0 (0) | 0 |
| steam #19 | — | 0.7 | 7 | 1.00 | 7 | 0 | shm 7 | 0 | 0 (0) | 0 |
| Alacritty #128 | 414185 | 0.6 | 6 | 1.00 | 6 | 0 | dmabuf 6 | 0 | 0 (0) | 0 |
| Alacritty #142 | 414338 | 0.6 | 6 | 1.00 | 6 | 0 | dmabuf 6 | 0 | 0 (0) | 0 |

Per client: commits/s · loop wakes carrying a commit/s · commits/wake
- pid 412211 · 177.1 commits/s · 138.9 wakes/s · 1.28 commits/wake · 4 surfaces
- pid 414435 · 15.9 commits/s · 15.7 wakes/s · 1.01 commits/wake · 2 surfaces
- pid 409228 · 14.3 commits/s · 13.0 wakes/s · 1.10 commits/wake · 2 surfaces
- pid 409187 · 12.6 commits/s · 12.5 wakes/s · 1.01 commits/wake · 1 surfaces
- pid 409250 · 3.0 commits/s · 3.0 wakes/s · 1.00 commits/wake · 1 surfaces
- pid 414363 · 2.4 commits/s · 2.4 wakes/s · 1.00 commits/wake · 1 surfaces
- pid ? · 0.7 commits/s · 0.7 wakes/s · 1.00 commits/wake · 1 surfaces
- pid 414185 · 0.6 commits/s · 0.6 wakes/s · 1.00 commits/wake · 1 surfaces

## Keyboard (4 inferred frame matches)
- Delivery→commit 51.06/194.08/194.08/194.08 ms · dispatch→present 58.48/205.72/205.72/205.72 ms

## Apps and surfaces (applied commits/s and latency in ms)
- files · 15.90 · 5.75/12.26/17.35/17.38
- panel · 12.64 · 8.67/10.20/16.95/18.04
- firefox · 6.22 · 8.52/16.68/17.75/17.75
- Alacritty · 4.84 · 9.24/19.31/19.65/19.65
- discord · 2.96 · 8.65/15.14/19.34/19.34
- io.github.Faugus.faugus-launcher · 2.37 · 8.25/9.21/14.78/14.78
- steam · 0.69 · 8.68/14.67/14.67/14.67
- thunderbird · 0.20 · 7.01/8.23/8.23/8.23
- wallpaper · 0.00 · —
- .firefox-wrappe #74 (pid 412211) · 103.99 · 8.50/8.68/13.44/16.70
- .firefox-wrappe #149 (pid 412211) · 66.86 · 8.35/8.69/15.41/16.67
- files #158 (pid 414435) · 15.01 · 5.61/11.57/17.35/17.38
- .thunderbird-wr #5 (pid 409228) · 14.12 · 8.24/8.68/9.28/9.28
- panel #2 (pid 409187) · 12.64 · 8.67/10.20/16.95/18.04
- firefox #152 (pid 412211) · 5.93 · 8.52/16.68/17.75/17.75
- discord #11 (pid 409250) · 2.96 · 8.65/15.14/19.34/19.34
- io.github.Faugus.faugus-launcher #145 (pid 414363) · 2.37 · 8.25/9.21/14.78/14.78
- files #154 (pid 414435) · 0.89 · 7.69/15.06/15.06/15.06
- steam #19 (pid 410953) · 0.69 · 8.68/14.67/14.67/14.67
- Alacritty #128 (pid 414185) · 0.59 · 8.81/19.65/19.65/19.65
- Alacritty #130 (pid 414205) · 0.59 · 8.60/19.48/19.48/19.48
- Alacritty #136 (pid 414266) · 0.59 · 9.03/19.16/19.16/19.16
- Alacritty #142 (pid 414338) · 0.59 · 9.23/19.31/19.31/19.31
- Alacritty #163 (pid 414478) · 0.59 · 10.02/11.68/11.68/11.68
- Alacritty #123 (pid 413350) · 0.40 · 9.24/15.70/15.70/15.70
- Alacritty #126 (pid 414165) · 0.40 · 8.95/15.35/15.35/15.35
- Alacritty #132 (pid 414225) · 0.40 · 8.56/15.50/15.50/15.50
- Alacritty #140 (pid 414317) · 0.40 · 8.77/15.20/15.20/15.20
- firefox #77 (pid 412211) · 0.30 · 10.83/17.02/17.02/17.02
- Alacritty #138 (pid 414286) · 0.30 · 8.55/11.01/11.01/11.01
- thunderbird #13 (pid 409228) · 0.20 · 7.01/8.23/8.23/8.23
- wallpaper #1 (pid 409185) · 0.00 · —
- ? #146 (pid 414382) · 0.00 · —

## Vulkan passes

| Pass | p50 ms | p99 ms | GPU share |
| --- | ---: | ---: | ---: |
| gpu-scene | 0.038 | 0.319 | 45.1% |
| gpu-upload | 0.002 | 0.348 | 28.4% |
| gpu-backdrop | 0.025 | 0.197 | 9.1% |
| gpu-blur-vertical | 0.009 | 0.115 | 5.2% |
| gpu-blur-downsample | 0.008 | 0.104 | 4.5% |
| gpu-blur-horizontal | 0.007 | 0.089 | 4.2% |
| gpu-output | 0.005 | 0.011 | 3.4% |
| gpu-effects | 0.000 | 0.000 | 0.1% |

## Costly clients

Ranked by compositor span time plus attributed GPU time.

| Surface | wm CPU ms | GPU ms | Commits/s | Steady-state warnings |
| --- | ---: | ---: | ---: | --- |
| files #158 | 33.260 | 31.534 | 15.0 | full-upload |
| wallpaper #1 | 6.258 | 17.734 | 0.0 | — |
| firefox #152 | 11.608 | 9.708 | 5.9 | full-upload |
| ? #74 | 14.308 | 1.592 | 104.0 | — |
| discord #11 | 3.108 | 6.155 | 3.0 | — |
| thunderbird #13 | 1.872 | 5.527 | 0.2 | — |
| Alacritty #138 | 2.188 | 3.945 | 0.3 | — |
| Alacritty #140 | 3.204 | 1.484 | 0.4 | — |
| Alacritty #123 | 2.900 | 1.456 | 0.4 | — |
| Alacritty #126 | 2.221 | 1.459 | 0.4 | — |
| firefox #77 | 1.620 | 1.888 | 0.3 | full-upload |
| ? #5 | 0.723 | 2.509 | 14.1 | — |
| Alacritty #128 | 1.596 | 1.440 | 0.6 | — |
| panel #2 | 1.757 | 1.088 | 12.6 | — |
| Alacritty #136 | 1.429 | 1.356 | 0.6 | — |
| io.github.Faugus.faugus-launcher #145 | 0.985 | 1.733 | 2.4 | — |
| ? #149 | 1.407 | 1.300 | 66.9 | — |
| Alacritty #130 | 1.469 | 1.195 | 0.6 | — |
| Alacritty #132 | 1.380 | 1.216 | 0.4 | — |
| Alacritty #142 | 1.320 | 1.208 | 0.6 | — |
| Alacritty #163 | 1.444 | 0.849 | 0.6 | — |
| files #154 | 1.245 | 0.988 | 0.9 | full-upload |
| steam #19 | 0.616 | 0.755 | 0.7 | full-upload |

## Surface uploads

| Surface | Uploads | Full | Bytes | Rects | Staging pool hit/miss | Staged / pinned bytes | GPU copy ms |
| --- | ---: | ---: | ---: | ---: | --- | --- | ---: |
| files #158 | 151 | 128 | 623,010,168 | 151 | 130/2 | 622,021,324 / 988,844 | 27.945 |
| firefox #152 | 55 | 55 | 182,642,128 | 55 | 52/3 | 182,642,128 / 0 | 8.270 |
| firefox #77 | 3 | 3 | 8,823,360 | 3 | 3/0 | 8,823,360 / 0 | 0.451 |
| files #154 | 8 | 5 | 6,709,088 | 8 | 6/1 | 6,318,464 / 390,624 | 0.379 |
| steam #19 | 7 | 5 | 5,948,260 | 7 | 1/0 | 1,009,020 / 4,939,240 | 0.256 |
| thunderbird #13 | 1 | 1 | 3,057,600 | 1 | 1/0 | 3,057,600 / 0 | 0.177 |
| panel #2 | 127 | 0 | 2,062,528 | 127 | 0/0 | 0 / 2,062,528 | 0.749 |

## Why not lazy

- files · 0/2 surfaces textured-only now · size ×2, alpha ×2, hidden ×2, effects ×2, texture ×2 · dwell effects 58%, size 42%, alpha 0%, hidden 0%
- firefox · 0/1 surfaces textured-only now · size ×1, alpha ×1, hidden ×1, resample ×1, effects ×1, texture ×1 · dwell resample 31%, effects 31%, texture 31%, size 6%
- thunderbird · 0/1 surfaces textured-only now · size ×1, resample ×1, effects ×1, texture ×1 · dwell size 25%, resample 25%, effects 25%, texture 25%
- panel · 0/1 surfaces textured-only now · effects ×1, texture ×1 · dwell effects 95%, texture 5%
- steam · 0/1 surfaces textured-only now · size ×1, effects ×1 · dwell effects 100%, size 0%

## Viewport damage

- discord #11 · surface damage 1482 px → buffer 90×23+2101+300 (0.1% of buffer)
- panel #2 · surface damage 6200 px → buffer 72×116+0+231 (7.0% of buffer)

## Viewport damage fallbacks (whole buffer uploaded)

- discord #11 · geometry changed this commit ×2

## Idle (0 gaps of at least 2 s, presentation)
No full sampling intervals inside measured idle gaps.
