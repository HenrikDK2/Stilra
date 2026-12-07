# Benchmarks

Use the [performance rules](../coding-guidance.md#performance) and [cost ranking](cost-ranking.md).

## Run

Tool: [wm-bench](../../packages/wm/wm-bench/).

- `nix develop -c just bench-help`: short flag and example reference for bench, Stage 2, gate and round.
- `nix develop -c just bench`, `bench quick` and `bench-stage2` collect the same default rows. Reports use three sessions, with eight samples per timed workload, four fresh processes per startup session and one-second idle windows. At these counts each session's p99 equals its maximum.
- `--area NAME` runs only that area, and `--list-areas` lists the choices. Gate and round also filter saved reports by area.
- `--full` restores the desktop matrix in bench and the 1,000-sample matrix in Stage 2 and prepared comparisons. Combine with `--area` for one expanded area. `bench --full --competitors` includes saved peer comparisons.
- Default rows cover wide loaded fake-KMS commit and key response, cadence and misses, 1080p key and pointer delivery, software composition at both sizes, 1080p idle CPU and memory, cold first frame, and wide SHM output capture. The compose area adds wide Vulkan.
- One scenario: `nix develop -c .target/release/wm-bench latency --scenario launch --iterations 100 --load --output launch.json` (after `just build`). `resources` takes `--output` too.
- Output: JSON with session percentiles, resource counters and hashes. Bench accepts `--output PATH`. The expanded desktop report writes Markdown and a weighted ranking.
- Needs Linux procfs, Python 3, foot (dev shell). Each command uses a fresh 0700 runtime dir and private socket, removed at exit.
- Run desktop memory rows with `nix develop -c taskset -c 7,15 just bench-ram .target/base .target/candidate --output .target/ram.jsonl`. Put the Xwayland store `bin` on `PATH` before launching if it is missing. Each snapshot holds release binaries and `examples/panel-fixtures`. Omit candidate for a baseline. Each run covers both renderers and sizes. The runner alternates release order across eight pairs by default. Add `--slideshow` for slideshow idle with the seeded wallpaper. Add `--watchers` to time initial battery, network and audio snapshots and NetworkManager agent registration from session start. Resume with the same snapshots, options and `--resume`.
- RAM values are KiB. Active and settled snapshots capture workload boundaries. Session peaks sample PSS, private dirty and USS every 100 ms and full-output clipboard export samples every 10 ms. RSS has a kernel high-water mark. Heap PSS counts the main `[heap]` mapping. Anonymous PSS includes mmap arenas and stacks. DRM residency depends on fdinfo support and can overlap CPU-visible pages.
- Desktop phases include greeter, idle, portal shortcut sessions, notification toasts, thumbnails, panel popup, screenshot editor and clipboard-only, five Wayland windows across workspace switches, a sixth X11 window, OSD, calibration, lock, Files exit and logout. Timings cover export, session socket readiness, polkit registration, greeter and lock draw, and the first map for wallpaper, screenshots, OSD and calibration.
- Add `--greeter-only` for repeated login startup and teardown, `--pixels` for visible frame hashes with a private time zone, `--redraws` for input latency and buffer churn after caret idle, and `--photo` for separate gradient and photo readiness.
- Run slideshow pairs with `nix develop -c taskset -c 7,15 scripts/dev/sandbox --bench python3 scripts/bench/bench_wallpaper_ram.py .target/base .target/candidate --output .target/wallpaper.jsonl`. Use `--jpeg` to encode the seeded photos with `cjpeg` and `--cut` for zero-duration slides. Settled memory precedes prefetch. Rotation peaks use 10 ms procfs samples and kernel peak RSS. Preparation durations come from the component trace. Cadence and FPS use client commits during the first fade.
- Run Files thumbnail pairs with `nix develop -c taskset -c 7,15 scripts/dev/sandbox --bench python3 scripts/bench/bench_files_ram.py .target/base .target/candidate --output .target/files-ram.jsonl`. Compares cropped Details, grid and zoom frames, visible fill time, worker and paint percentiles, and cache payload, PSS and private dirty through directory exit.
- [Desktop RAM](2026-12-07-desktop-ram.md) ranks resident process costs and separates GPU residency.
- [Stage 2 component inventory](2026-12-06-s2-components.md) ranks the desktop component endpoints and records settled process memory.
- After a `just journey` build, use `taskset -c 2,10 nix develop -c scripts/dev/sandbox --bench python3 scripts/bench/bench-shell-frost.py .target/flow` to measure calendar, toast and NetworkManager prompt composition and idle wakeups. The script alternates opaque and frosted themes across eight pairs at 5120×1440, at scale 1.15.

Default output: 1920x1080. Override with `WM_BENCH_SIZE=5120x1440 just bench` or `wm-bench latency --size 5120x1440 ...`. Load uses two spin workers and a photo-like video surface with full damage on each callback.

## Owner captures

1. From a text-console login, run `STILRA_PROFILE=1 stilra-session`. For a desktop chooser, set `STILRA_PROFILE=1` in the session launch environment. Press Super+Shift+F12 when lag happens. Severe or repeated frame misses also save a report automatically.
2. Run `stilra-profile scenario` and follow the five prompts. The report lists misses and p99 for each phase.
3. Run `stilra-profile bisect` and repeat the same interaction for each state. The summary compares each state to the baseline. Temporary settings expire after 30 seconds and the config file keeps its original contents.

Find reports under `${XDG_STATE_HOME:-$HOME/.local/state}/stilra/profiles`. Renderer changes need a restart. The cursor-plane comparison requires hardware cursor support.

## Sandbox profiles

Set `WM_PROFILE` to a host output directory. Each sandbox gets a private subdirectory.

`frames.jsonl` includes the planned and observed KMS timeline, atomic attempts (including TEST_ONLY), and a primary cause plus any contributing causes. The **Why frames missed** section in `report.md` groups those causes and stage percentiles by output. An `unobserved` cause marks a late frame whose recorded spans cannot establish why. A GPU fence wake measures when the compositor handled readiness. When available, GPU timestamps give completion time and include clock alignment uncertainty. Buffers whose fences are waited on inside KMS have no compositor-observed readiness timestamp.

Run the fault attribution bench on an assigned CPU pair. The scheduler case pins wm and the competing processes to CPU 1. Use `--overhead` for eight alternating recording-off/on pairs at each output size, or add `--size WIDTHxHEIGHT` to select one size.

```sh
WM_PROFILE=/tmp/frame-profile nix develop -c taskset -c 1,9 scripts/dev/sandbox --bench python3 scripts/bench/bench-frame-profile .target/release/wm-bench --renderer software --frames 48
```
Session reports include Perfetto traces, frame records and procfs samples. Perf counters
stay off inside the sandbox. Profile only the rows under investigation.

Fixed-refresh game input profiles also write `game-callback-delivery.json` with the
client commit, synthetic flip and callback receipt times. GPU rows include the fence
signal time. Join samples to the Perfetto `page-flip` event by its flip timestamp,
then use `presentation-feedback` and `wayland-flush` to locate compositor delivery.

- `WM_PROFILE=/tmp/journey-profile nix develop -c just journey terminal`
- `WM_PROFILE=/tmp/bench-profile nix develop -c just bench quick --area input`
- `WM_PROFILE=/tmp/stage2-profile nix develop -c just bench-stage2 --only keys --output /tmp/stage2.json`
- `WM_PROFILE=/tmp/ab-profile nix develop -c just bench-ab A B client-commit` with prepared releases under `.target`.
- `WM_PROFILE=/tmp/session-profile nix develop -c just session run foot`

`session run` keeps the compositor and command in the same sandbox and exports the profile
when the command exits. Use the rolling trace from registered components that are still
connected when the capture ends.

The report groups event-handler time by poll token and capture copy and worker time
by stream. Perfetto includes per-thread scheduler counters from procfs. Keyboard
links follow delivery to the next commit from the focused surface within 250 ms, then
to render and presentation where observed. The client response is inferred.

## Slots

- `scripts/lib/bench_slot.py` assigns each slot one physical core with both SMT siblings, intersected with the current CPU affinity mask. The lowest core stays free for the desktop. Use `scripts/dev/sandbox --bench COMMAND` to claim on the host and pass the pinned slot into the sandbox.
- Claims queue in arrival order for each slot. A claim for a disjoint slot can proceed while an earlier claim waits. Claims drop abandoned tickets, skip machine-wide tickets from older runners, and report elapsed wait time.
- Slot IDs come from the full topology. Restricting CPU affinity can shrink or hide a slot while preserving its ID and lock path.
- `WM_BENCH_SLOT=<n>` picks slot n. Leave it unset to take an available slot. `WM_BENCH_LOCK_DIR` moves the lock files.
- GPU, memory bandwidth and L3 stay shared between slots. On the 5800X3D, each slot has its own L2 cache and all slots share the same 96 MiB L3.
- Machine (5800X3D, owner keeps core 0, mask CPUs 1-7,9-15): slots 0–5 cover cores 2–7 in order. Slot 6 covers core 1 (CPUs 1,9). Pin builds to keep them off active benchmark slots.
- Older runners use a separate queue. Slots on previously available cores share their legacy two-core group lock, so an older runner holding that lock can block both cores until it exits.

Alternate A/B and B/A runs on the same slot and match neighbour load for comparisons, including wide outputs.

## Scenarios

- Input (`python3 scripts/bench/bench-input .target/flow [--smoke] [--device touchscreen|tablet|keyboard|relative|drag]`, after `just flow-tools`): fake evdev FIFO write to touch motion, pen motion, the keyboard layout indicator or scaled relative pointer motion, or virtual pointer to drag motion at a second client. Runs at 1920x1080 and 5120x1440.
- Vulkan drag (`JOURNEY_WORKERS=1 JOURNEY_RENDERERS=vulkan nix develop -c just journey windows`): real foot, Files and Alacritty at 5120×1440, scale 1.15. Reports submission and fence percentiles, damaged pixels and fake KMS flip gaps without timed frame readback.
- Capture (`just bench capture`, `scripts/bench/bench-capture RELEASE [--smoke] [shm|sealed|dmabuf|wlr-shm|wlr-sealed|wlr-dmabuf]`): main-thread copy µs per delivered ext-image-copy-capture (or `wlr-` prefixed: wlr-screencopy `copy_with_damage`) frame (trace `capture-frame copy-ns`) for photo full damage, a quarter-output terminal window and cell typing, per buffer kind, at 1920x1080 and 5120x1440, for output, window and other-workspace window sources (window µs include the composite); display compose µs with and without a window capture; display compose µs of full-damage photo with and without an output portal stream re-armed after every frame (must stay flat); compose µs of a fullscreen 10-bit PQ surface with and without capture; cursor-only frames (pointer motion over a still surface, cursor embedded); static-share wakeups and PSS.

- Zero-copy (`scripts/bench/bench-zero-copy RELEASE [--smoke] [--size WxH]`): per renderer, fullscreen video client commit -> present (direct, compose, fake-KMS plane) and full-output compose µs (Vulkan also to fence) for `WM_BENCH_BUFFER=shm|udmabuf|gpu`. `gpu`: two device images in the first tiled modifier wm advertises at bind (else LINEAR), filled once and reattached with full damage, like a game swapchain; needs `/dev/dri/renderD128`.
- Animations (`taskset -c 4,12 scripts/bench/bench-animations RELEASE --sandbox --against CANDIDATE`): eight alternating pairs on both renderers at 1080p and 5120×1440. Rows cover open, retile, focus, close, touchpad swipe and instant workspace switch. Reports compose and fence time, process CPU per frame, settled PSS and idle wakeups, plus headless completion gaps and estimated missed periods. Use `--smoke` for one 640×480 pair or omit `--against` to compare animations on and off.
- Compose stages (`scripts/bench/bench-compose-stages RELEASE [--size WxH] [--render-node PATH]`): paired RADV sessions with fresh and primed shader caches. Reports the slowest CPU compose breakdown for the initial frame, first and second window, backdrop refilter, and workspace switch.
- Panel blur (`just bench-panel-blur`, `scripts/bench/bench-panel-blur RELEASE [--smoke] [--size WxH] [--scenario NAME]`): the real `panel` over a photo wallpaper at 1920x1080 and 5120x1440. Rows: cold compose with every region tile built, hover redraw compose over a static background (blur tiles must be 0), a fading wallpaper behind the rail (tiles rebuilt per frame, blur build ns), a one-line-per-frame terminal beside the rail, 10 s idle wakeups and compositor PSS. Run it on a build without the feature for the plain-glass baseline.
- A/B: `nix develop -c scripts/bench/bench-ab REV_A REV_B client-commit -n 5 --size 5120x1440`. Accepts release directories or `wm` paths too. Both sides share the current helper build (or `--helper`) and its sibling wallpaper binary.
- Stage 2 capture area: output and window copies, compositor idle, native-size ScreenCast delivery to a real PipeWire consumer (full and cell damage, MemFd and DMA-BUF where available), and atomic PNG publication for portal and local screenshots. Both renderers run at both sizes. ScreenCast latency pairs each frame with the latest benchmark surface commit preceding the frame header's compose timestamp.

## Content

Static clients default to a terminal or browser. Animated load and commit clients pan a seeded color texture. Terminal animation scrolls one 16 px line per callback, browser animation scrolls 3 px under fixed chrome. Clients honor configured size and rotate two SHM buffers on release. The PQ client uses 10-bit noise over a horizontal ramp. Private desktop sessions start with an output-sized photo wallpaper. Effects and transition workloads generate their own slide images.

- Set `WM_BENCH_CONTENT=terminal|browser|video` (`text|ui|photo` aliases for native surfaces), `WM_BENCH_SEED=17`, `WM_BENCH_DAMAGE=auto|cell|line|25%|full`, or `WM_BENCH_SHADOW=1`. Damage overrides animate the named patch against a static base. Content hashes describe generated textures before cropping or shadow application.
- Comparisons: `synthetic-solid`, `synthetic-checkerboard`, `synthetic-period16` content; `synthetic-patch` on the PQ client. Set `WM_BENCH_WALLPAPER=synthetic-none` for sessions, `synthetic-solid` for the desktop transition, or `synthetic-gradient` for effects. Use `scripts/bench/bench-hdr-surfaces target/release synthetic-dense --smoke` for the fixed 10-bit alpha regression. The pacing correctness flow uses `synthetic-solid` to hold pixels fixed across deadlines. Set `WM_BENCH_LAUNCH=synthetic-blank` for idle foot. Report filenames record overrides. Synthetic ranking rows carry the selected names.

## Method

- Join: half-open send-to-cutoff intervals; setup, warm-up, cleanup excluded.
- Incomplete or nonmonotonic sequences and timeouts are counted separately; any lost sample fails the run. A focus timeout stops injection.
- JSON records requested and attempted counts.
- Percentiles: sample `ceil(n * p / 100)` of the sorted set.
- Active resources: sampled until the load client's 512th frame callback.
- A frame is a compositor submission; headless has no refresh rate; storage bytes can be zero on cache hits.

## File manager

Run `WM_FILES_BENCH_PAIRS=8 nice -n 15 taskset -c 6,14 nix develop -c just bench-files`. Each private software session starts with a small Home folder, then opens a directory of 10,000 files. The 1920×1080 session uses a 1240×780 window, and the 5120×1440 session tiles the window. Four scroll modes rotate through the runs. The first run compares a 400×400 capture after the same scroll notch.

Startup ends at the first frame callback. Navigation ends at the first commit with names, and metadata ends when sizes and dates are available. The runner samples 24 consecutive wheel notches, then four filter edits. Scroll CPU includes the frame callback, and filter time covers matching and the model update. The idle sample counts voluntary switches over two seconds with the timers disarmed. PSS covers Home and the scrolled 10k list after spare buffers are released.

## Stage 2

- Capture: `nix develop -c just bench-stage2 --output /tmp/after.json`. Use `--smoke` for a path check, or `--software-only` for hosts without Vulkan. Omit `--output` to write `stage2-<host hash>.json` beside this file, with a suffix for either variant.
- `--area churn` cycles foot, GTK, Qt, Files navigation and menus, workspace switches, screencopy and output scale reloads at 1920×1080. Each renderer has a 30 s deadline. After three warm-up cycles, up to eight timed cycles check wm and Files FD counts and a 3 MiB PSS tolerance. The log shows which FD targets changed. Vulkan traces also check cached and retired texture counts.
- `--area energy` records wm CPU time, voluntary context switches and available DRM engine time at idle and under 60 Hz pointer motion, a blinking foot cursor, typing and a 30 fps generated video workload. The raw report includes whole-package RAPL energy when sysfs permits reading it.
- `--area energy-idle` samples private desktop and service processes on both renderers. Rank rows by `wakeups_per_s` and `cpu_ms_per_s`. Wakeups use voluntary context switches as a proxy. The panel row includes its in-process notification service. Select `--only idle_desktop` for settled services or `--only idle_slideshow` for prefetch and one flip.
- Startup area (`just bench-stage2 --area startup`) times the compositor, the real greeter and session, and app launches at both output sizes on both renderers. The desktop uses a private greetd conversation and records a capture after panel and wallpaper map. Service rows cover private D-Bus readiness, the PipeWire socket, WirePlumber spawn, portal names, agent registration requests, the notification service name and toast frame, and the lock watcher's logind session lookup. App rows measure the first role commit and map, then the compositor's first post-map frame. The lock screen endpoint is the client's draw acknowledgment. The screenshot editor starts from Print. The panel tooltip starts from pointer motion, and the calendar and dashboard start from their shortcuts. Cold uses fresh private HOME and XDG directories. Warm reuses a primed private XDG cache with fresh processes and HOME. The kernel page cache is shared. `just bench-round BEFORE AFTER --release-dirs --area startup` uses at least eight alternating pairs with one cold and one warm launch per workload and side in each pair.
- Failed captures keep the printed `.partial.jsonl` checkpoint under `.target`. The first line holds report metadata and each later line holds one completed row. Stage 2 replaces the final JSON only after a successful capture.
- For an isolated startup rerun, add `--only cold_start`, `--only startup_timeline`, `--only desktop_startup`, `--only app_startup` or `--only panel_startup` to a paired comparison. Startup rows report latency. A scenario-wide resource snapshot includes setup and multiple launches, so it cannot be attributed to an individual startup stage.
- `--area input` measures virtual input delivery, key and click response commits, cursor-plane motion to simulated 120 Hz KMS flips, and settled mapped-client idle CPU and wakeups at both sizes on each renderer. Virtual input and fake scanout exclude device and panel latency.
- `--area multimonitor` measures frame cadence on both outputs, compositor CPU and wakes with one output idle, cross-output drag, and replug to first frame. The default uses the same native mode on both outputs for baseline comparisons. Set `WM_MULTIMONITOR_MIXED=1` to exercise a 1920×1080 at 60 Hz secondary instead. Its scale is 1.5 in both cases.
- `--area color` measures matched SDR frames with and without ICC or night light, plus PQ frames with ICC, at both output sizes on each renderer. All color rows use the same photo wallpaper.
- `--area idle` samples per-thread `/proc` CPU time and voluntary context switches over two seconds after startup settles. Rows cover wm with default idle stages, a static wallpaper, panel, portal, polkit and NetworkManager agents, and `stilra-session`. The OSD must exit after its overlay. The launcher waits on a second headless compositor. A private bus supplies agent registrations. The window may include a panel clock minute boundary.
- `--area video` measures full-damage SHM video at scale 1.5, native scale with and without effects, and settled mapped-client idle, at both output sizes on each selected renderer.
- For a video A/B on the Stage 2 host, run `taskset -c 6,14 nix develop -c scripts/bench/bench-ab .target/RELEASE_A .target/RELEASE_B --area video`.
- Compare: `nix develop -c just bench-gate BEFORE.json AFTER.json`. Exit 0 means no regression, 1 means at least one regression, and 2 means invalid or incompatible reports. The gate runs separately from `just check`.
- For a shorter round, collect with `--only resize --output /tmp/after.json` (repeat `--only` for more scenarios). Both comparison commands also accept matching partial reports, or select exact rows with `--row`.
- Game producer diagnostics: `just bench-stage2 --area game --only game_fixed_mapped_loaded --only game_input_mapped_loaded --output .target/game-mapped.json`. These use mapped writes to the same SHM slots with the same pixels and damage.
- On the render-node host, `--area game` scores the GPU rows. Each key drives a Vulkan clear of a reused DMA-BUF slot after the previous frame callback. The client imports the Vulkan completion fence into the acquire timeline and checks presentation feedback against the fake KMS flip. The fake clock does not wait on plane fences. Vulkan DMA-BUF export and DRM timeline syncobjs are required. Hosts without `/dev/dri/renderD128` keep the SHM score.
- Select `--area game --only game_gpu_loaded --output PATH` to report GPU render completion to fake flip at both sizes. The client reads the submitted sync file's signal timestamp after receiving feedback and the frame callback, on the same monotonic clock as the flip. Missing timestamps and flips that precede completion by at least one microsecond invalidate the capture.
- Report: `nix develop -c just bench-round BEFORE.json AFTER.json`. Use repeated `--row 'Operation / Size / Renderer / Effects'` to select the area and omit proven hardware-floor rows. Binary size prints for reference but never counts toward the summed gain.
- For a new paired capture, pass `--release-dirs RELEASE_A RELEASE_B` to either comparison command. Prepare both releases before running it. It snapshots each directory once and alternates A/B then B/A across repeats. Add `--software-only` to omit Vulkan. `scripts/bench/bench-ab RELEASE_A RELEASE_B --area NAME --report-dir NEW_DIR` saves both reports for the gate. Repeat `--only` to isolate game, color, component or multimonitor workloads.
- XWayland pairs use `--area xwayland --iterations 16` with `Xwayland` on PATH. The configure row measures denied tiled size requests through `ConfigureNotify`. With `vkcube` on PATH, the FIFO Vulkan XCB row measures headless compositor frame intervals.
- XWayland input diagnostics use `--area xwayland --only xwayland_motion_delivery` for virtual motion through Xwayland to a core X11 `MotionNotify`. Select `--only xwayland_key_delivery` for steady focused key receipt or `--only mixed_xwayland` for mixed window changes. Missing samples fail the run.
- Capture the DMA-BUF supplement with `nix develop -c just bench-stage2 --gpu-dmabuf --output /tmp/dmabuf.json`. This uses Vulkan on `/dev/dri/renderD128` and the private headless plane model. Use two supplement reports with `bench-gate` and `bench-round`.
- `--area components` runs wallpaper crossfade, PPM decode, native-size placement, fill resampling, initial slide paint and MPRIS property handling. Fill resampling scales and crops one 1280×720 input at both output sizes. Select with `--only wallpaper`, `--only wallpaper_kernels` or `--only mpris_events`. For reused release directories, build `-p stilra-image --features slideshow --example wallpaper-kernels` and `-p stilra-mpris --example mpris-events` for the selected rows. MPRIS latency gives nanoseconds per decoded event in 4,096-event batches after private-bus discovery. Standalone process CPU includes setup.
- The component client rows (`editor_frames`, `calibrate_frames`, `osd_frames`) time configure or input to the client's Wayland commit, editor save to atomic PNG publication, and power menu dismissal to process exit.
- `--only lock_frames` times launch to first acknowledged lock frame and lock process CPU through that frame. Each trial unlocks using the existing private test helper.
- The gate compares medians of session summaries. Each threshold is the largest of 5%, three times the larger MAD across the two sides, and the metric's absolute floor (`bench_compare.py`). Executable size is informational. Match host, kernel, CPU slot and workloads. For example, set `WM_BENCH_SLOT=0` to reproduce a slot 0 baseline. Keep neighbouring slots quiet and finish builds before measuring.
- The round score gives each metric category one vote. It averages signed percent gains within each category, then sums them. Latency uses p99 and RAM uses PSS. Other percentiles and RSS stay visible for diagnosis. Unavailable GPU measurements are skipped. A primary metric rising from zero makes the stop verdict undefined.
`scripts/bench/bench-competitors` writes a dated `*-competitors.json` in this directory. Use `--output` for exploratory runs. Pass `--pairs 8 --case sway-pixman` to alternate wm and sway-pixman on each size. Each pair identifies its competitor and records execution order. Count only complete pairs. The ranking selects the latest dated file and compares the lowest median for matching output, workload and units. Callback intervals and compositor submission latency have different endpoints.
Run with `WLR_SCENE_DISABLE_DIRECT_SCANOUT=1` for sway composition rows. Stock sway can hand a tiled video buffer straight to its headless output. Compare the stock row as a user-visible workload and the composition row for rendering cost.


## GPU profile checks

- `nix develop -c taskset -c 2,10 just dmabuf-gpu-profile` exercises the Vulkan copier with real GPU-backed client buffers and requires a steady-state readback warning in Costly clients.
- `nix develop -c taskset -c 2,10 just journey terminal` checks the GPU blur share and compares it with the visible backdrop.
- GPU pass p50/p99 use per-frame totals for frames that ran the pass. Shares divide aggregate pass time by aggregate timestamped GPU frame time. Calibrated alignment uses Linux monotonic time. The fallback bounds the offset by submission and fence observation and reports the uncertainty.
- GPU clock correlation pairs frame timestamps with recent read-only AMD sysfs samples in `gpu-state.jsonl`. Costly clients ranks measured compositor spans and attributed GPU work. CPU time in this table is the union of each surface's measured compositor intervals. Readback, full upload and CPU conversion warn after at least three events spanning 100 ms. `report.json` includes counts and per-second rates by surface and Wayland connection for the recording.
- Hardware cursor and scanout planes run outside the Vulkan command stream. The compositor uses CPU blending when it has to embed the cursor in a capture.

The profiler overhead run alternated eight release pairs on CPUs 2,10. Each arm ran 32 measured SHM commits or floating-window drag inputs on a private headless display. The on arm enabled `STILRA_PROFILE=1` for the compositor. The collector ran separately in the readback and GPU clock checks. Cells give the medians across sessions, with the off arm first. CPU, GPU and switches cover the workload window.

| Driver | Size | Workload | p50 latency ms | p99 latency ms | CPU ms | GPU ms | PSS KiB | Voluntary switches |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| RADV | 1920×1080 | Compose | 2.26 → 2.11 | 3.35 → 5.90 | 71.3 → 72.7 | 21.7 → 21.7 | 52,564 → 54,862 | 130.5 → 131.5 |
| RADV | 1920×1080 | Windows | 0.31 → 0.32 | 1.95 → 2.35 | 23.2 → 24.3 | 5.36 → 5.57 | 36,406 → 38,572 | 98 → 101 |
| RADV | 5120×1440 | Compose | 6.37 → 8.89 | 13.54 → 14.34 | 206.7 → 213.8 | 40.0 → 40.7 | 99,884 → 102,036 | 129 → 125 |
| RADV | 5120×1440 | Windows | 0.26 → 0.28 | 1.98 → 2.14 | 26.9 → 29.4 | 6.37 → 6.38 | 38,975 → 41,083 | 102.5 → 100.5 |
| lavapipe | 1920×1080 | Compose | 10.32 → 10.30 | 15.58 → 16.49 | 703.9 → 699.5 | — | 124,575 → 127,965 | 457 → 1,363 |
| lavapipe | 1920×1080 | Windows | 9.89 → 10.42 | 14.93 → 18.59 | 746.6 → 773.1 | — | 105,889 → 108,905 | 436 → 1,191.5 |
| lavapipe | 5120×1440 | Compose | 26.34 → 28.67 | 39.62 → 39.10 | 1,632.1 → 1,765.3 | — | 203,070 → 208,764 | 445 → 1,397.5 |
| lavapipe | 5120×1440 | Windows | 18.99 → 18.32 | 31.16 → 26.14 | 1,343.5 → 1,400.7 | — | 148,448 → 157,162 | 461 → 1,185 |

Latency, CPU and reported GPU time stayed within the run's noise gates. Both RADV windows rows and the wide lavapipe windows row exceeded the PSS gate. All lavapipe rows exceeded the switch gate. Mesa's lavapipe flushes its pipe context at completion-stage timestamp writes. [Mesa timestamp implementation](https://chromium.googlesource.com/external/gitlab.freedesktop.org/mesa/mesa/%2B/0e20c07faef2b9768a6ce7ccade1962775581fdf/src/gallium/frontends/lavapipe/lvp_execute.c)

A second eight-pair run covered the six flagged rows. Lavapipe switches rose 2.60–3.02× across all four rows. RADV 1080p windows again exceeded the PSS gate (36,586 → 38,871 KiB). Both RADV windows rows crossed the p50 latency gate on the repeat (0.228 → 0.242 ms at 1080p and 0.242 → 0.259 ms at 5120×1440). The enabled profiler exceeds the overhead target.

In a RADV 1080p blur recording, vertical, horizontal and downsample passes accounted for 52.9% of measured GPU time. The forced readback validation warned on 101 readbacks at 320×240 and 1920×1080. The wide fixture stopped at its pixel assertion with profiling enabled and with the original fixture run with profiling disabled.
