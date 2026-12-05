# Roadmap

Only current and missing work. Done work lives in `phase1.md` (behavior) and git history. Stages run in order; a stage starts when the one before it ends, except items marked parallel. Latency and footprint rules from `phase1.md` apply everywhere.

| Stage | Outcome | Status |
| --- | --- | --- |
| 1 | WM and panel features: side panel, screen sharing, zero-copy/GPU renderer, other missing WM features | now |
| 2 | Bug fixing and performance: beat every competitor, then the 5 % rule | after 1 |
| - | On hold: file manager | later phase, owner decides start |
| - | Hardware verification (owner TTY run) | anytime, owner |

## 1. WM and panel features

Feature order: finish one before starting the next (its optimization phase included): side panel -> screen sharing -> zero-copy/GPU renderer -> other missing WM features. Parallelize the current feature first; agents go to the next feature only when the current one has no independent work left. Reuse extraction slices (`design/reuse/`) run alongside.

### Side panel

Spec `phase1.md#panel`, interaction design `design/panel/rail.md`, `design/panel/dashboard.md`. Done: rail, drawer, LIVE chip, calendar popup, tiles hidden without hardware, close never kills layer surfaces.

- Done: working rail clicks, installed apps only (bookmarks + running), switcher redesign, TILE and app grid removed, app menu, tooltips, wheel, urgency, live app list; dashboard tile grid, status group redesign, Ethernet detail, slider drag/scroll, media skip, Wi-Fi password, Clear all.
- Done: dashboard accordion (inline detail cards under their row, pill split toggles, header battery pill, per-app volume rows with app icon and per-stream mute, stream add/remove flow, VPN "Off", mute and Sound flows).
- Done: small panel labels align dominant vertical glyph edges at physical scale.
- Missing: Bluetooth pairing and paired-device connect (fixture `panel-fixtures bluez` agent ready; panel needs a BlueZ agent object and device list), Sound inputs (no Pulse source parsing), header action buttons (no lock or power component), calendar month scroll flow, Night light tile (wm IPC).
- Missing: incremental repaint on workspace switch (a plan change resets buffers and shape caches; needs layout-diff damage), flows for window cycling by wheel and X11 urgency, optimization phase after the rework.

### Screen sharing

Design `design/screenshare/`, decision 0004, contract `research/2026-12-04-xdp-portal-contract.md`. Real-consumer check: `just share-real`. Done incl. optimization phase, LIVE chip, data-control, primary selection.

- Done: Screenshot PickColor (loupe over frozen wm capture), GlobalShortcuts (portal over `wm_share_v1` v2, approval dialog with editable triggers and conflicts, remembered binds, NUM modifier, manage entry + `ShortcutsChanged`); flows drive the real PickColor overlay and the dialog (`portal-*` in session-smoke, helper `examples/portal-frontend`).
- Missing: manage UI in panel or settings (only the D-Bus entry exists); Num Lock state is wm-tracked, not read from the keyboard LED; dialog has no search or scroll beyond six rows.
- Optimization rule (owner): a few ms extra share latency is fine. Use every technique that cuts wm main-thread time, CPU or memory: async capture off the main thread (pool job + eventfd completion), GPU/dmabuf copies, frame coalescing, pacing to consumer demand, damage-only copies, deferred low-priority work. The display path never pays for sharing.

### Zero-copy and GPU renderer (decision 0003)

Plan `research/2026-12-04-zero-copy-gpu-plan.md`. Vulkan renderer (`--renderer`) behind software default.

- Done: S4 bench rows, S7 plane planner, S8 KMS scanout (hardware unverified), S10 renderer, S11 GPU effects + optimization phase, udmabuf direct present, KMS dmabuf latch (no CPU fence wait on planes), tiled game dmabufs on planes with async lease import, client dmabufs sampled in place on Vulkan.
- Done also: game path bench rows, software-fallback pixels for sampled dma-bufs, explicit sync (`linux-drm-syncobj-v1`: KMS `IN_FENCE_FD` and Vulkan wait on acquire fences, eventfd wait for unsubmitted points, release points; bench row `udmabuf-syncobj/kms-plane`). S14 device-lost fallback (software repaint, copier restore, retry; `--gpu-retry`, `WM_TEST_DEVICE_LOST` hook). S13 KMS GPU targets on the fake device (3 exported images per output, plane modifiers ∩ Vulkan export, ADDFB2 with modifiers, render fence as `IN_FENCE_FD`, rotation on flip, buffer-age damage, dumb-buffer fallback on loss/refusal; hardware unverified). S12 GPU HDR (headless PQ output stage, native HDR surface images, tuning, night light, ICC; flows `gpu_flow` `hdr-*`, `color-*`).
- In flight: YCbCr surfaces. Optimizations paused until stage 2 (staging copy, submit floor, overlay repaint).
- Missing, in order: device-lost on real hardware (flows simulate it; GPU-only dma-bufs show black until their next commit when the copier device died too), S13 leftovers (`--backend kms --renderer vulkan` draw glue: Session::draw composing via `gpu_scan_out`, KMS-timed callbacks; XR30/PQ scanout of the S12 code image (HDR outputs with a scanout chain compose in software); check GPU scene skips overlay-plane surfaces), GPU captures (frames fall back to software while a capture reads them), `--renderer auto` as default only after it wins every row; explicit sync on hardware (pending-fence flows need sw_sync, skipped without), `wp_drm_lease_device_v1` (VR headsets).

### Output scale

- Done: output `scale`, XWayland native scaling (`xwayland-scale`, `Xft.dpi`), X11 floating hug (`_GTK_FRAME_EXTENTS`), `wp_fractional_scale_v1`, `wp_viewporter`, buffer scale and transform, xdg-output, commit-time resampling of non-1:1 buffers, reload, scaled window borders (2 logical px), `xdg_surface.set_window_geometry` (border, layout, hit test, animations use the geometry), `wl_pointer.set_cursor` surfaces (software, nested overlay, KMS plane dry-run, shm and linear dma-buf pixels), capture cursor image (direct captures, cursor sessions), portal stream cursor modes (hidden, embedded, metadata), KMS cursor plane at device cap size with software fallback for larger images. Bench row `client_frames_scaled`. `stilra-wlclient` fractional scale (`stilra-scale`, `SurfaceScale`): panel (rail, dashboard, popups), wallpaper, portal picker/region/loupe/consent draw at physical size (flows `client-scale-*`).
- Missing: optimization phase (resample cost per commit; GPU-side bilinear sampling instead of the CPU resample on Vulkan), XSETTINGS and X cursor size; GPU-only dma-buf cursor buffers; `wl_surface.preferred_buffer_scale` and `wl_output.scale` fallback for portal overlays; `wm-calibrate` and the files app still draw at scale 1.

### Multiple outputs

- Done ([design](design/multi-output.md)): output list in State, one `wl_output` global per output, headless `--outputs N`, one canvas with per-output crops, workspace per output, focus/swap/pointer crossing, floating drop onto another output, per-output layer shell and fullscreen, `output NAME { enabled = no }` off/on (same path as hotplug). Flows `outputs-windows`, `outputs-workspaces`, `outputs-move-window`, `outputs-hotplug`.
- Missing, in order: per-output scale and fractional preferred scale by largest overlap (phase 5; pointer in logical space), `output NAME { scale, position, mode, hdr }`, panel and wallpaper one surface per `wl_output` (phase 4), `wl_surface.enter/leave` and foreign-toplevel/workspace-group output per output, capture source and picker per output, per-output damage/frame callbacks (presented output only), KMS multi-connector planning dry run (phase 6), nested host window per output (phase 7), per-output HDR/color.

### Window management and input

- Done: animations (open, close, retile, workspace slide, outline focus fade), focus follows mouse, cursor-shape, xdg-activation, toplevel icons, text-input-v3 + input-method-v2 (IME), nested desktop (`just desktop`: input capture, software cursor, live resize).
- Optimization phases paused until stage 2 (owner); first wins merged (animated paint, shared libs).

### Session

Spec `phase1.md#session-lock`. Done: `ext-session-lock-v1` in wm (hidden content incl. captures, input only to the lock client, crash stays locked, relaunch), component `lock` (UI, `unix_chkpwd` auth, logind `Lock` and suspend watcher `lock --watch`), `Mod+L`, `PasswordField` in `stilra-ui`, Caps Lock modifier. Flows `session-lock*`.
- Missing: idle locking (`ext-idle-notify-v1` in wm, then `lock --idle`), `lock { }` config block and wm-supervised `lock --watch`, multi-output lock surfaces beyond one, lock surface capture flow (output and window), fingerprint/other auth, lock client keyboard layout, delay inhibitor via a real `Inhibit` fd (needs `SCM_RIGHTS` in `stilra-dbus`).

### Input devices

- Done: `input <pattern>` blocks with live reload (accel flat/adaptive, speed, natural scroll, tap, left-handed, scroll method, typing protection, key repeat); touchpad (tap, click by finger count, two-finger and edge scroll, palm and typing rejection); `zwp_pointer_gestures_v1` (swipe, pinch, hold); three/four-finger workspace swipe; touchscreen (`wl_touch`, output mapping, focus); `zwp_tablet_manager_v2` pen and pad buttons; multiple XKB groups, layout switch binding and panel indicator event; fake-device flows (`WM_TEST_EVDEV`).
- Missing: workspace swipe that follows the fingers (needs per-window offsets in the renderer); tap-and-drag, thumb detection, click areas; tablet rings, strips and additional tool types; device hotplug in the KMS session; per-device options for keyboards that also have a pointer; gesture config (finger count, overview swipe).

### Other missing features

In flight: multi-output phase 2; GlobalShortcuts approval UI. Queued: panel brightness/night light hooks (after panel). Added by owner, in flight: idle notify/inhibit + output power + suspend, OSD + power menu, touch, tablet, keyboard layouts (input-devices-2). Shift-drag tiling preview, font sharpness (owner).

- YCbCr surface rendering, remaining: KMS overlay planes for YUV (planner `render/planes/scene.rs`, COLOR_ENCODING/COLOR_RANGE, fake device / dry-run); disjoint-plane import verified on lavapipe only as refused (it sizes each plane like the whole image), untested on hardware. Done: CPU decode of udmabuf NV12/P010/YUYV/YU12 (`libs/color` `yuv`); Vulkan `VkSamplerYcbcrConversion` sampling of GPU Y'CbCr buffers, pipelines cached per conversion; copier plane readback for everything else, so no advertised buffer is refused; reconversion on representation change without attach.

### Color pipeline

- Done (HDR outputs, software and headless Vulkan): `output` keys `vividness`, `brightness` (scales reference white, HDR PQ untouched), night light (`night-*`: kelvin, clock or sun schedule, smooth fade), `icc` (v2/v4 matrix and LUT profiles to display primaries); all live on reload. Vulkan uses a light pass and a PQ encode pass. Flows `color-*`, `capture-hdr*`; bench rows `full+vivid|night|all`.
- Done (SDR outputs and capture, software path): SDR output stage (`render/sdr_output.rs`): brightness, night light, ICC primaries plus per-channel tone response on headless, nested and KMS SDR, flows `color-sdr-*`; KMS dry run plans a per-channel `GAMMA_LUT` (`kms-gamma`); HDR capture offer of XRGB2101010 PQ on wlr-screencopy and ext-image-copy for headless HDR (`capture-hdr-negotiated`; portal stays SDR); `wm_panel_v1` v3 brightness and night light requests and events (`color-panel-control`).
- Missing: Vulkan SDR output tuning (tuned SDR uses the CPU stage), live KMS `GAMMA_LUT` commit (dry run only; needs hardware test) and `CTM` + `DEGAMMA_LUT` for display primaries, panel hookup of the color IPC (brightness slider, night light tile), HDR capture on KMS scanout (pixels write-only) and through portal streams, ICC full LUT pipelines (SDR uses a per-channel response), SDR stage speed (single-thread, no pixel pool), vector kernel for night-shifted HDR windows.

## 2. Bug fixing and performance

Starts when stage 1 is done. No new features. First fix known bugs and leftovers from stage 1 reports; then performance work follows one ranked list, weighted by how often each cost occurs.

Goal: fastest compositor on the market, every feature on. Frame budget is an alarm, never a target. Benchmark against KWin, sway, Hyprland, niri on this machine; beat each on every comparable row. Architecture changes (zero-copy, direct scanout, planes, GPU composition) are in scope when measured faster.

Latency is top priority, games first: minimal client-GPU-frame-done to photon for fullscreen and windowed games, with zero fps cost (throughput regressions rejected). Same priority for input latency: key/button press and mouse motion -> client delivery -> photon. Measure per stage: evdev event -> compositor read -> client delivery -> client commit -> fence signaled -> latch -> KMS commit -> scanout, p50/p99, at 120 Hz with VRR on and off, 1000+ Hz mice.

### Method

1. Measure every cost at 5120x1440@120 and 1920x1080, idle and under load: per-stage latency (input -> dispatch -> state -> compose -> present), CPU per frame and per event, memory per process/window/output, wakeups, startup, disk I/O, binary size. Include wallpaper, panel, XWayland, config reload, effects, floating drags.
2. Weight each cost by frequency from `benchmarks/usage-profile.md`.
3. Rank by cost x frequency. Overrides: missed frame budget or visible stall ranks first, then game frame-to-photon latency; continuous costs (memory, idle wakeups) weighted by time held.
4. `benchmarks/cost-ranking.md`: rank, cost, value, best competitor value, frequency, weighted impact, floor, where, cause, owner.
5. Take the top unowned row; profile, fix, measure; keep only wins beyond noise with no regression; one commit per change with before/after.
6. A pass = list top to bottom once, then re-measure and re-rank; record per-pass gains.

### Stop rule

First gate: every comparable row beats the best competitor (`scripts/bench/bench-competitors`). Then passes continue until three in a row each gain under 5 % (total weighted impact, and no single row 5 % or more). Gains count only beyond noise. Rows at a proven hardware or kernel floor are excluded.

### Missing

- Re-measure open items of `research/2026-12-04-bench-overfit-audit.md` (sections 2 and 5: effects, HDR, wallpaper/shm) on realistic content.
- Quiet full `just bench` + `scripts/bench/bench-competitors` on realistic content; regenerate ranking; next pass on losing rows.
- Known losing rows (last quiet run): CPU per callback vs sway pixman, PSS with one client, key p50/p99 at 1920x1080.
- Physical key-to-photon rig; record gap to software proxies.
- Tail-capable baselines (p99 noise under 5 %); regression gate in `just check`.
- Game latency path: direct scanout of the fullscreen game buffer (S8) and overlay planes for windowed games; latch the newest ready buffer at the last moment (fence-aware, non-blocking, drop superseded frames, mailbox semantics); repaint scheduling from measured compose time to just before vblank; VRR fullscreen; no compositor copy or extra queued frame on the game path; input-to-photon rig.
- Input latency path: read evdev on readiness and forward each event to the focused client immediately (never held until the next frame), batch by SYN_REPORT only; hardware cursor plane moved by its own KMS update, not by compose; relative pointer and pointer constraints for games; high-rate mice without per-event allocation or extra wakeups; realtime priority for the input thread of the main loop if measured.
- Candidates (rank by measurement): KMS evdev-to-commit; remaining copy for nonuniform translucent surfaces; wayland-rs dispatch allocations and flush batching; wallpaper decode/scale/transition peaks; XWayland first start (57 ms) and key delivery (27 µs vs 15 µs native); memory per window/output; binary size; hostile/slow clients, memory pressure, realtime priority.

### Protocols

- Done: xdg-decoration (server-side only), single-pixel-buffer-v1, alpha-modifier-v1, content-type-v1 (game: async flip, photo/video: no VRR), xdg-dialog-v1 (modal blocks parent), xdg-system-bell-v1 (`bell` command), xdg-toplevel-tag-v1 (`app tag:<name>` rules), xdg-foreign-v2, security-context-v1 (privileged globals hidden). Flows in `scripts/flows/protocol_batch_flows.py`.
- Done: xdg-toplevel-drag-v1 (pointer tear-off and drop), commit-timing-v1 and fifo-v1 (presentation clock and frame completion), wp_drm_lease_device_v1 (headless fake KMS only).
- Missing: hardware DRM leasing, drag icons and non-pointer grabs, atomic timed updates of synchronized subsurface trees, a visual bell flash, alpha-modifier below 1 % steps (rounded to whole percent today), single-pixel-buffer without the memfd page (one anonymous file per buffer).

## On hold: file manager

No agents until the owner starts it. Spec `phase1.md#files`, design `design/files/` (slices S0-S22 there), decision 0005. Remaining, in design order: S3 `stilra-sys` additions, S5 `files-core`, S6 thumbnails → S7 app skeleton → S8, S9, S11, S12, S13, S14, S16 → S10 extract, S15 clipboard/drag → S22 compress, S17 decoders → optimization phase.

## Hardware verification (owner)

Procedure: `hardware-test.md`. Unverified until run: KMS session, input devices, VRR (fullscreen cadence, range floor), HDR scanout (XR30, metadata, SDR fallback, VT restore), VRR + HDR flicker, calibration client on panel, nested/KMS frame pacing, KMS direct scanout (after S8). Exit: daily-usable TTY session on the 5120x1440@120 panel with baselines recorded.
