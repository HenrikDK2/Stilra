# Benchmarks

Record size and before/after numbers with units in the commit message. Keep detailed evidence here or in the roadmap. Merge generic lessons into [performance rules](../performance.md) as one-line bullets. Measurement practice and limits live there.

## Run

Tool: [wm-bench](../../packages/tools/wm/wm-bench/).

- `nix develop -c just bench-help`: short flag and example reference for bench, Stage 2, gate and round.
- `nix develop -c just bench`, `bench quick` and `bench-stage2` collect the same default rows. Reports use three sessions, with eight samples per timed workload, four fresh processes per startup session and one-second idle windows. At these counts each session's p99 equals its maximum.
- `--area NAME` runs only that area, and `--list-areas` lists the choices. Gate and round also filter saved reports by area.
- `--full` restores the desktop matrix in bench and the 1,000-sample matrix in Stage 2 and prepared comparisons. Combine with `--area` for one expanded area. `bench --full --competitors` includes saved peer comparisons.
- Default rows cover wide loaded fake-KMS commit and key response, cadence and misses, 1080p key and pointer delivery, software composition at both sizes, 1080p idle CPU and memory, cold first frame, and wide SHM output capture. The compose area adds wide Vulkan.
- One scenario: `nix develop -c .target/release/wm-bench latency --scenario launch --iterations 100 --load --output launch.json` (after `just build`). `resources` takes `--output` too.
- Output: JSON with session percentiles, resource counters and hashes. Bench accepts `--output PATH`. The expanded desktop report writes Markdown and a weighted ranking.
- Needs Linux procfs, Python 3, foot (dev shell). Each command uses a fresh 0700 runtime dir and private socket, removed at exit.

Default output: 1920x1080. Override with `WM_BENCH_SIZE=5120x1440 just bench` or `wm-bench latency --size 5120x1440 ...`. Load uses two spin workers and a photo-like video surface with full damage on each callback.

## Slots

- `scripts/lib/bench_slot.py`: every bench entry point calls `claim()` after its cargo build. Slot = 2 physical cores (4 logical CPUs, both SMT siblings), cut from the CPUs in the current affinity mask. The lowest cores stay free for builds, checks and agents (slots = cores / 2 - 1).
- Claims enter one FIFO, including explicitly selected slots and exclusive claims. At the head, a claim takes the first compatible free flock, then pins the bench and its children. The kernel releases locks on exit, including after a crash. Claims report elapsed wait time.
- Slot IDs come from the full topology. Restricting CPU affinity can shrink or hide a slot while preserving its ID and lock path.
- `WM_BENCH_SLOT=<n>` picks slot n. `WM_BENCH_SLOT=none`: exclusive, waits for every slot bench and blocks new ones (final quiet runs). `WM_BENCH_LOCK_DIR` moves the lock files.
- GPU, memory bandwidth and L3 stay shared between slots.
- Machine (5800X3D, owner keeps core 0, mask CPUs 1-7,9-15): 3 slots on cores 2-7; core 1 is left for builds. Cores in the mask but outside slots only matter if builds are pinned; unpinned builds spill onto slots.

### Slot drift

`just bench quick` rows (median of 6 runs vs 4 alone files in slot 0; 8 samples per run, so single-file noise is ±10-90%, p99 worse):

- 2 identical benches in the other slots: median drift over 40 rows p50 +43%, p99 +71%. Worst: 5120x1440 Workspace switch +149..287%, Wallpaper transition frame +31..161%, Client commit +44..107%, Layout change off +99%, Float drag +57..89%. 1920x1080 input rows (key, pointer, focus): +10..80%, within noise for most.
- `just check` (lint, tests, release build) beside it: median drift p50 +12%, p99 +8%, inside noise.
- Slot numbers compare only against runs under the same neighbour load. Absolute baselines need `WM_BENCH_SLOT=none`: `just bench --full` and `scripts/bench/bench-ab` at width >= 5120 request it automatically. Other benches with 5120x1440 rows (planes, tearing, zero-copy, effects, capture, panel-blur) stay slot-pinned: use them for before/after under quiet neighbours, not absolutes.
- Cause not isolated (shared L3, DRAM bandwidth, lower boost clock with more cores busy).

## Scenarios

- Focus: alternate Super+Right / Super+Left between two shm windows; paced by focus acknowledgements.
- Launch: Super+Return launches foot printing a deterministic terminal corpus; wait for its keyboard leave; Super+D closes foot before the next iteration.
- Load: two CPU spin processes + one output-sized shm window committing full damage every frame callback; starts before four warm-up iterations.
- Held pointer grabs move an output-sized stock window, drag a half-sized floating client over a tiled client, or resize that floating client with its right edge inside the output.
- Scaled commit (`client_frames_scaled`): the commit client at scale 1 on a 1.5 output; each frame resamples the client image to physical size.
- Latency comes from wm's trace `frame` events.
- Input (`python3 scripts/bench/bench-input .target/flow [--smoke] [--device touchscreen|tablet|keyboard|relative|drag]`, after `just flow-tools`): fake evdev FIFO write to touch motion, pen motion, the keyboard layout indicator or scaled relative pointer motion, or virtual pointer to drag motion at a second client. Runs at 1920x1080 and 5120x1440.
- Capture (`just bench capture`, `scripts/bench/bench-capture RELEASE [--smoke] [shm|sealed|dmabuf|wlr-shm|wlr-sealed|wlr-dmabuf]`): main-thread copy µs per delivered ext-image-copy-capture (or `wlr-` prefixed: wlr-screencopy `copy_with_damage`) frame (trace `capture-frame copy-ns`) for photo full damage, a quarter-output terminal window and cell typing, per buffer kind, at 1920x1080 and 5120x1440, for output, window and other-workspace window sources (window µs include the composite); display compose µs with and without a window capture; display compose µs of full-damage photo with and without an output portal stream re-armed after every frame (must stay flat); compose µs of a fullscreen 10-bit PQ surface with and without capture; cursor-only frames (pointer motion over a still surface, cursor embedded); static-share wakeups and PSS.

- Zero-copy (`scripts/bench/bench-zero-copy RELEASE [--smoke] [--size WxH]`): per renderer, fullscreen video client commit -> present (direct, compose, fake-KMS plane) and full-output compose µs (Vulkan also to fence) for `WM_BENCH_BUFFER=shm|udmabuf|gpu`. `gpu`: two device images in the first tiled modifier wm advertises at bind (else LINEAR), filled once and reattached with full damage, like a game swapchain; needs `/dev/dri/renderD128`.
- Animations (`scripts/bench/bench-animations RELEASE [--smoke] [--size WxH] [--renderer software|vulkan]`): three content windows; compose µs per frame during a retile (Super+Tab) and an outline focus fade (Super+Right), against `animations = off`; frame gap, CPU per frame, idle wakeups over 1 s after the animation ends. Default sizes 1080p and 5120x1440.
- Panel blur (`just bench-panel-blur`, `scripts/bench/bench-panel-blur RELEASE [--smoke] [--size WxH] [--scenario NAME]`): the real `panel` over a photo wallpaper at 1920x1080 and 5120x1440. Rows: cold compose with every region tile built, hover redraw compose over a static background (blur tiles must be 0), a fading wallpaper behind the rail (tiles rebuilt per frame, blur build ns), a one-line-per-frame terminal beside the rail, 10 s idle wakeups and compositor PSS. Run it on a build without the feature for the plain-glass baseline.
- A/B: `nix develop -c scripts/bench/bench-ab REV_A REV_B client-commit -n 5 --size 5120x1440`. Accepts release directories or `wm` paths too. Both sides share the current helper build (or `--helper`) and its sibling wallpaper binary.
- Scenarios: `client-commit`, `client-commit-hdr-sdr`, `client-commit-hdr-pq`, `focus`, `launch`, `drag`, `drag-over-tile` and `resize-visible-edge`. Use `--help` for options.
- Pairs alternate A/B and B/A. The report shows medians of run p50, run p99 and run CPU/frame, plus the range of run p99 values.

## Content

Static clients default to a terminal or browser. Animated load and commit clients pan a seeded color texture. Terminal animation scrolls one 16 px line per callback, browser animation scrolls 3 px under fixed chrome. Clients honor configured size and rotate two SHM buffers on release. The PQ client uses 10-bit noise over a horizontal ramp. Private desktop sessions start with an output-sized photo wallpaper. Effects and transition workloads generate their own slide images.

- Set `WM_BENCH_CONTENT=terminal|browser|video` (`text|ui|photo` aliases for native surfaces), `WM_BENCH_SEED=17`, `WM_BENCH_DAMAGE=auto|cell|line|25%|full`, or `WM_BENCH_SHADOW=1`. Damage overrides animate the named patch against a static base. Content hashes describe generated textures before cropping or shadow application.
- Comparisons: `synthetic-solid`, `synthetic-checkerboard`, `synthetic-period16` content; `synthetic-patch` on the PQ client. Set `WM_BENCH_WALLPAPER=synthetic-none` for sessions, `synthetic-solid` for the desktop transition, or `synthetic-gradient` for effects. Use `scripts/bench/bench-hdr-surfaces target/release synthetic-dense --smoke` for the fixed 10-bit alpha regression. The pacing correctness flow uses `synthetic-solid` to hold pixels fixed across deadlines. Set `WM_BENCH_LAUNCH=synthetic-blank` for idle foot. Report filenames record overrides. Synthetic ranking rows carry the selected names.
- Smoke a content mode with `WM_BENCH_CONTENT=browser nix develop -c .target/release/wm-bench latency --scenario focus --load --iterations 4 --size 640x480 --output /tmp/focus.json`. Smoke effects with `nix develop -c scripts/bench/bench-effects target/release --size 640x480 --frames 36`.
- Layout has two configurations: unchanged clients and a background terminal that updates a line before each layout switch. Layered grabs run over a terminal updating one line per callback. The pointer follows a seeded sweep with short reversals.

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

S7 measured eight runs per mode and output on CPUs 6,14. All four modes matched the reference crop at both sizes. Times below are milliseconds. Scroll uses the median run percentile, with the minimum in parentheses. The p99 of each 24-notch run is its slowest notch.

| Output | Scroll path | Client CPU p50 | Client CPU p99 | Compositor CPU p50 |
| --- | --- | ---: | ---: | ---: |
| 1920×1080 | Redraw | 0.500 (0.483) | 0.621 (0.591) | 0.591 (0.559) |
| 1920×1080 | Alternate buffers | 0.256 (0.232) | 2.878 (2.818) | 0.588 (0.560) |
| 1920×1080 | Reuse with exposed-band redraw | 0.228 (0.215) | 0.622 (0.599) | 0.593 (0.562) |
| 1920×1080 | Retained viewport | 0.125 (0.123) | 3.089 (2.205) | 0.173 (0.164) |
| 5120×1440 | Redraw | 3.400 (2.709) | 5.341 (3.553) | 5.960 (4.216) |
| 5120×1440 | Alternate buffers | 3.415 (2.255) | 18.056 (17.116) | 6.228 (4.301) |
| 5120×1440 | Reuse with exposed-band redraw | 1.698 (1.314) | 3.512 (2.257) | 6.572 (5.358) |
| 5120×1440 | Retained viewport | 0.249 (0.242) | 22.756 (20.790) | 0.342 (0.335) |

Opaque scale-1 lists use the viewport for steady scrolling. Rebuilding the crop when scrolling beyond the cached rows misses the scroll CPU budget in the tail. Fractional-scale and translucent lists use the parent SHM buffer. The retained list costs about 1.9 MiB more PSS at 1080p and 17.9 MiB more at 5120×1440 than buffer reuse.

Viewport mode at 1080p had median startup/navigation/metadata of 103.044/10.187/31.008 ms and median slowest filter edit of 0.648 ms. At 5120×1440 those values were 126.454/16.707/44.490 ms and 0.667 ms. Startup minimums of 93.192 and 112.445 ms still missed the 25 and 35 ms targets. Wide navigation and metadata met their targets at the minimum of 10.927 and 39.191 ms. The wide medians missed both. Font discovery and the initial window paint are startup profile candidates.

Viewport mode had zero idle wakes in every run. Median Home/10k PSS was 8,952/14,533 KiB at 1080p and 28,640/50,605 KiB at 5120×1440. Navigation through metadata used 11.845/20.374/0 ms (main/loader/operations CPU) at 1080p and 21.459/26.850/0 ms wide. The checked release executable is 1,560,080 bytes, below panel's 2,269,368 bytes.

`nix develop -c just bench-files --thumbnails` measures fill on private software outputs at 1920×1080 and 5120×1440. Each grid shows 48 files, half PNG design captures and half 6000×4000 baseline JPEG fixtures. A fresh client first fills an empty disk cache, then another client reads that cache. The runner compares the resulting frames, counts cache hits, and reports elapsed time to the last visible thumbnail frame, loader tile latency, process CPU, client PSS and idle switches.

## Desktop ranking

### Stage 2 rounds

- App frames: `nix develop -c scripts/bench/bench-app-frames AFTER BEFORE calibrate`. Build both revisions in release mode with `cargo build --locked --release --workspace --bins --example flow-client` and pass their release directories. Repeat with `osd`, `picker` and `thumbnail`. The app bench verifies frame bytes and alternates 100 pairs at each output size. First commits start at configure acknowledgment; thumbnail repaints start at the share-pool ready event. Calibrate and OSD start a process per sample, while the picker reopens in the same portal process.
- Solid surfaces: run the same app-frame bench with `solid-software` and `solid-vulkan`. Each sample times a fresh fullscreen single-pixel commit through a Wayland roundtrip. The Vulkan row uses lavapipe.
- Capture: `nix develop -c just bench-stage2 --output /tmp/after.json`. Use `--smoke` for a path check, or `--software-only` for hosts without Vulkan. Omit `--output` to write `stage2-<host hash>.json` beside this file, with a suffix for either variant.
- Compare: `nix develop -c just bench-gate BEFORE.json AFTER.json`. Exit 0 means no regression, 1 means at least one regression, and 2 means invalid or incompatible reports. The gate runs separately from `just check`.
- For a shorter round, collect with `--only resize --output /tmp/after.json` (repeat `--only` for more scenarios). Both comparison commands also accept matching partial reports, or select exact rows with `--row`.
- Report: `nix develop -c just bench-round BEFORE.json AFTER.json`. Use repeated `--row 'Operation / Size / Renderer / Effects'` to select the area and omit proven hardware-floor rows. Binary size prints for reference but never counts toward the summed gain.
- For a new paired capture, pass `--release-dirs RELEASE_A RELEASE_B` to either comparison command. Prepare both releases before running it. It snapshots each directory once and alternates A/B then B/A across repeats. Add `--software-only` to omit Vulkan. `scripts/bench/bench-ab RELEASE_A RELEASE_B --area NAME` runs the same area in alternating pairs.
- Set `WM_BENCH_PHASES=1` for per-session wall phases on stderr. These cover the shared session harness, and report idle settling separately from sampled idle time.
- Expanded Stage 2 frame and input rows default to 1,000 observations after four warmups, in each of three fresh sessions. Nearest-rank p99 leaves ten observations above its rank per session. Judge tail stability from the independent session spread, since adjacent frames can correlate. Idle has three independent two-second windows and no latency percentile.
- Game rows use a fullscreen shared-memory client with and without two CPU workers. `game` and `game_loaded` end at the compositor frame trace. `game_fixed` and `game_fixed_loaded` use the 120 Hz fake clock with VRR off. Each fake flip interval splits at the client commit into callback delivery plus client preparation, then commit to simulated vblank. `game_fixed_input` times a virtual key press through a fullscreen client redraw to its simulated flip under CPU load. Physical input-to-photon timing stays on owner hardware.
- For key-response attribution, pass `--input-trace --software-only` and select `game_fixed_input`, `game_input_idle`, `game_input_cell_loaded`, and `game_input_cell` with repeated `--only`. The client redraws from its key handler. The full case rewrites the output-sized SHM buffer, and the cell case changes 8×16 pixels. Injection follows the previous callback, so the input phase is near the start of each refresh. The diagnostic build timestamps the queued keyboard press, start of the corresponding client flush, and start of fake KMS latch. Use ordinary builds for executable size and regression comparisons.
- `nix develop -c scripts/bench/bench-layer-callback .target/release` opens 100 fresh flow-client layers per size on private software headless outputs. It matches the first buffered commit to its callback object and compares the scheduled tick to the first refresh boundary after composition. For the app first-frame profiling fixtures, pass `--osd PATH_TO_PROBE` or `--picker PORTAL_PROBE_DIRECTORY`. Those app builds request a callback on their first buffered commit.
- Capture the [DMA-BUF supplement](stage2-6ed332bc-gpu-dmabuf.json) with `nix develop -c just bench-stage2 --gpu-dmabuf --output /tmp/dmabuf.json`. This uses Vulkan on `/dev/dri/renderD128` and the private headless plane model. Use two supplement reports with `bench-gate` and `bench-round`.
- Fresh import steps create a new Wayland buffer over one of two released device images. Cached update steps alternate prefilled images that differ in their top-left quarter. Both time a request on the step client's stdin through its next frame callback. Those samples include IPC and callback pacing. The trace verifies fresh imports, cached reuse and Vulkan completion. `gpu_record_to_fence_ns` includes recording, submission and fence delivery.
- Plane rows time the planner trace with dry-run tiled modifier caps. They verify the fullscreen buffer reaches the primary plan and the tiled buffer reaches the overlay plan beside two SHM neighbours. CPU and DRM engine counters cover the whole measured frame sequence, including composition. The supplement takes counters after warmup and at the final callback.
- CPU is summed compositor scheduler time, wakeups use voluntary context switches, and RSS/PSS are endpoint snapshots. The desktop matrix includes workload setup and warmup in active resource totals. GPU uses elapsed DRM engine time summed across distinct compositor client/engine pairs, so parallel engines can overlap. Unavailable GPU counters are null. Executable size is release `wm` bytes.
- The gate compares medians of session summaries. Each threshold is the largest of 5%, three times the larger MAD across the two sides, and the metric's absolute floor (`bench_compare.py`). Binary size has an exact threshold. Match host, kernel, CPU slot and workloads. For example, set `WM_BENCH_SLOT=0` to reproduce a slot 0 baseline. Keep neighbouring slots quiet and finish builds before measuring.
- The round score gives each metric category one vote. It averages signed percent gains within each category, then sums them. Latency uses p99 and RAM uses PSS. Other percentiles and RSS stay visible for diagnosis. Unavailable GPU measurements are skipped. A primary metric rising from zero makes the stop verdict undefined.
- Swipe preview uses the same fake touchpad as the workspace flow and a continuously committing `wm-bench` video client. Build release `wm` and `wm-bench`, then run `taskset -c 3,11 nix develop -c python3 scripts/bench/bench_swipe.py .target/release --binary OLD_WM --binary NEW_WM --output BEFORE.json --output AFTER.json`. Use the assigned CPU pair. The script alternates eight paired sessions at each size and renderer and checks the revealed background outside timing. Each headless completion gap contributes the number of 8.33 ms periods it rounds to beyond the first.

Expanded desktop reports measure the [usage profile](usage-profile.md) in three fresh runs per operation at 1920×1080 and 5120×1440. One scenario alone: `python3 packages/tools/wm/wm-bench/src/desktop_report.py target/release/wm-bench --only wallpaper` (JSON rows, ns). Effects on sets window opacity to 80% and blur radius to 20. The headless callback target is 120 Hz. Slow frames can lower the delivered rate.

- Fixed effects rows measure compositor compose time over wallpaper at 75% opacity, blur radius 24 and 20% frost. Redraw uses a still wallpaper. Fade counts frames that rebuild blur. Each run takes the first five qualifying frames after window map for cold max and uses the rest for percentiles. Both full and quick use 512 client callbacks per run. The separate `just bench effects` command keeps its 80% opacity, blur radius 20 and 0% frost defaults.
- Full desktop runs use 100 samples per run. Quick uses eight. Continuous metrics use five windows per run. Small samples give coarse tails.
- Input uses private virtual devices. Key press ends at the client's pressed event. Free pointer motion ends when the driver reads the pointer helper's sync acknowledgement and includes its pipe and scheduling overhead. Grab motions, focus, layout and workspace shortcuts end at frame submission.
- Client commit/frame spans full-damage shm commit to submission. HDR-on alternatives use SDR shm or the PQ flow client with effects off, at the same commit frequency. Window map starts at the compositor map event. Unmap starts at the driver's termination signal and includes client teardown.
- Config reload spans atomic rename to successful apply. Autostart spans valid config application to spawning a newly due shell command. Startup spans process creation to readiness plus a socket connect.
- Wallpaper runs an actual two-image fade. Client protocol timestamps span frame callback delivery to the next commit, including protocol logging overhead. This excludes compositor time.
- Idle wakeups use voluntary context switches per second with one static client. PSS uses endpoint snapshots from those windows. Active CPU sums scheduler time across compositor threads and divides by wall time over 120 callbacks with one full-output SDR client. The HDR-on alternative runs with effects off.
- The expanded non-quick run refreshes [cost-ranking.md](cost-ranking.md). Expanded quick runs write a separate dated ranking. Set `WM_BENCH_LABEL` to record machine conditions. Regenerate from a saved report with `python3 packages/tools/wm/wm-bench/src/cost_ranking.py REPORT.json --label "loaded machine, indicative"`.

`scripts/bench/bench-competitors` writes a dated `*-competitors.json` in this directory. Use `--output` for exploratory runs. Pass `--pairs 8 --case sway-pixman` to alternate wm and sway-pixman on each size. Each pair identifies its competitor and records execution order. Count only complete pairs. The ranking selects the latest dated file and compares the lowest median for matching output, workload and units. Callback intervals and compositor submission latency have different endpoints.

Run with `WLR_SCENE_DISABLE_DIRECT_SCANOUT=1` for sway composition rows. Stock sway can hand a tiled video buffer straight to its headless output. Compare the stock row as a user-visible workload and the composition row for rendering cost.
