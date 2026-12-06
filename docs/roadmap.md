# Roadmap

See the [behavior specification](behavior.md). After merge, lead alone clears the slice from **Now** and applies the slice report's `roadmap:` line to **Done**, **Next**, and **Blocked** as applicable.

| Stage | Outcome | Status |
| --- | --- | --- |
| 1 | WM and panel features | done |
| 2 | Bug fixing and performance | next, locally after the owner's live trial |
| - | High-level API phases | done |
| - | Hardware verification | owner, anytime (live trial via `~/nixos` stilra-desktop) |

## Now

| Work | Area |
| --- | --- |
| Owner live trial of the desktop | owner |
| Screenshot package (approved design) | live-screenshot |

## Next (unblocked, not started)

- API leftovers: remaining native D-Bus callers (wm logind), full flow fixture unification, MPRIS growth, shared Runtime dispatch clones messages per listener, panel layer-popup setup, toolkit rectangle adoption, login lease lifecycle.
- Tooling leftovers: Cargo feature keys without a matching donor, historical rebase/timestamp validation, cold Clippy cost, leaf-edit rebuild variance.
- Files: existing 1080p viewport checksum mismatch in `bench-files`.
- File manager: AVIF thumbnails; TIFF 1/4/16-bit, CMYK, planar.
- VM journey (`just vm-test`, first optimization phase slice): logout leaves user environment keys the test expects gone; compare with pre-login baseline, then rerun Weston selection and shared software/Vulkan guest cases. Passing: greetd/PAM login, wrong password, virtio input, pkexec, no-damage presentation, fractional lock.
- Flash to drive: security review (Polkit prompt flow, device identity during authorization, protected-disk detection on real hardware).
- Stage 2 (paused): wide cold frame, ICC round 2, Vulkan effects-off compose, callback CPU vs sway, wide game cadence under load, wide game key-to-flip, wide effects drag and fade (`benchmarks/cost-ranking.md`).

- Upstream Wayland dispatch epoll `Vec` (384 B per key turn).
- Upstream Xwayland: compiled-keymap input and deferred GLX probing (cache trial 57.6 -> 46.4 ms cold map, needs patched Xwayland).


## Blocked

| Work | Waits for |
| --- | --- |
| Files view persistence (flow gap) | file manager |
| Flow gaps: Caps Lock LED, HDR restore, DRM copy fences, touchscreen hotplug, resource measurement | owner hardware run |
| Live KMS acceptance (`tty-check`; agents gated by `--dry-run`) | owner hardware run |
| KMS session, live `GAMMA_LUT`, HDR scanout, VRR, KMS timing, device-lost, explicit sync, DRM lease, disjoint YUV import, KMS input hotplug | hardware run (`hardware-test.md`) |

## Done

- Window management and input: tiling, floating, drag previews, animations, focus policies, gestures, tablet, touchscreen, IME and XWayland.
- Outputs and color: per-output workspaces, scale, transforms, hotplug, nested outputs, HDR, calibration, ICC and night light.
- Rendering and KMS: software default, Vulkan effects, DMA-BUF, explicit sync, scanout, plane targets and device-loss fallback.
- Screen sharing: portal and direct capture, source selection, capture ring, cursor modes, permissions, notification hold, screenshots, PickColor and GlobalShortcuts.
- Shell: panel, dashboard, calendar, media and system controls, OSD, polkit, greetd greeter, lock and idle power policy.
- Files: list and grid, thumbnails, bookmarks, archive operations, removable drives, clipboard and drag, FileManager1 activation and image flashing.
- Shared APIs: shell client facade, GUI, services, platform and protocol libraries; component crates own app policy.
- Tooling: scoped lint, cached builds, named headless flows, parser robustness and paired benchmark gate.
- Live trial fixes: greeter exec, mouse, shm, polkit, local logs and crash files, evdev roles, login env and shell, Look rendering (software dma-buf copy), dark Sunity cursor default, Firefox dma-buf release, session teardown, portal-only screenshare picker, Alacritty default with KDE blur, Chromium RGBA dma-bufs, local KMS swapchain repair damage (drag lag), square edge-flush panel, aspect-based default layouts (3-column on 32:9), PipeWire buffer reset on window resize, journey load flakes, Files executable/AppImage launch, informational session teardown logs, panel presses kept through clock ticks, KMS page flips for callback-only frames without standalone vblank, NixOS-driver VM journey up to fractional lock.
- Stage 2: [cost ranking](benchmarks/cost-ranking.md) and [renderer baseline](benchmarks/2026-12-05-s2-renderer-comparison.md).

## Stage 2: bug fixing and performance

No new features. First known bugs and stage 1 leftovers, then performance by one ranked list.

Goal: fastest compositor, every feature on; frame budget is an alarm, not a target. Beat KWin, sway, Hyprland, niri on every comparable row (`scripts/bench/bench-competitors`). Games first: client-frame-done to photon and input to photon, p50/p99, 120 Hz, VRR on/off, 1000+ Hz mice, zero fps cost.

Method:
1. Measure per-stage latency, CPU per frame/event, RAM, GPU time, wakeups, startup, binary size at 5120x1440@120 and 1920x1080, idle and loaded.
2. Weight by frequency (`benchmarks/usage-profile.md`), rank in `benchmarks/cost-ranking.md`; missed frames and game latency first.
3. Take the top row, fix, keep wins beyond noise, one commit per change with before/after.

Stop rule (owner): per area, rounds of several tweaks; a round whose % gains summed over latency, CPU, RAM, GPU and wakeups stay under 10 % ends the area; binary size never counts. Rows at a proven hardware floor are excluded.

Areas to optimize: capture ring while sharing (lavapipe p99 +181 µs at 1080p, +1254 µs at 5120x1440; `capture/indicator.rs`, `vk/display_overlay.rs`, `bench-capture --ring`), resize at 5120x1440 (p99 97.6 ms effects off, 113 ms on; ranking in `benchmarks/cost-ranking.md`), rotated wlr capture at 5120x1440 (p99 1.1 ms), resample on GPU, staging copy, submit floor, swipe preview under load (round 2 running).

Known starting points: fixed-refresh KMS p99 at 5120x1440 swings 15-33 ms on the fake device (game path, first); losing rows vs sway (CPU per callback, PSS with one client, key latency at 1920x1080); game path (newest-ready-buffer latch, repaint just before vblank, direct scanout, VRR); input path (forward each evdev batch at once, cursor plane by its own update); XWayland first start and key delivery; physical key-to-photon rig; p99-capable baselines and a regression gate.
