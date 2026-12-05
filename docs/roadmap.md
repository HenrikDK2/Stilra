# Roadmap

Behavior lives in `phase1.md`, history in git. After merge, lead alone clears the slice from **Now** and applies the slice report's `roadmap:` line to **Done**, **Next**, and **Blocked** as applicable.

| Stage | Outcome | Status |
| --- | --- | --- |
| 1 | WM and panel features | now |
| 2 | Bug fixing and performance | after stage 1 |
| - | File manager | on hold, owner starts it |
| - | Hardware verification | owner, anytime |

## Now

| Work | Area |
| --- | --- |
| OSD + power menu | shell |
| Qt clients: outputs at startup, text-input enter/leave order | wm |
| Tooling speed round 2 (optimization rounds) | tooling |

## Next (unblocked, not started)

- **Outputs:** ext-workspace group per output; per-output capture source, picker, damage and frame callbacks; KMS multi-connector planning (`mode`); nested host window per output; per-output HDR/color (`hdr`); panel-per-output flow.
- **Tests:** Rail menu and right-click flows exceed the 0.5 s budget under CPU contention.
- **Panel:** Bluetooth pairing and connect; Sound inputs; calendar month scroll flow; card flows for notification inline reply and media title paging; flows for app icon and muted glyph; slider keyboard focus; incremental repaint on workspace switch; flows for wheel window cycling and X11 urgency.
- **Screen sharing:** shortcut manage UI (D-Bus entry exists); Num Lock from keyboard LED; shortcut dialog search/scroll; embedded cursor scaled with the stream; free slot for metadata cursor moves.
- **GPU renderer:** GPU captures (captures fall back to software); KMS overlay planes for YUV; bottom-sited chroma on the GPU path; Vulkan SDR tuning (tuned SDR uses the CPU stage).
- **Scale:** XSETTINGS and X cursor size; X-initiated resize ignores frame extents; `preferred_buffer_scale` fallback for portal overlays; `wm-calibrate` at scale; GPU-only dma-buf cursors.
- **Input:** send relative pointer deltas in logical units from scaled outputs.
- **Color:** `CTM` + `DEGAMMA_LUT` (dry run); full ICC LUT pipelines; HDR capture through portal streams.
- **Input:** workspace swipe that follows the fingers; tap-and-drag, thumb detection, click areas; tablet rings, strips, more tools; per-device options for keyboards with a pointer; gesture config.
- **Protocols:** drag icons; non-pointer grabs; atomic timed updates of synced subsurface trees; visual bell flash; alpha-modifier below 1 %; single-pixel-buffer without a memfd page.
- **Session:** fingerprint auth; delay inhibitor via a real `Inhibit` fd (`SCM_RIGHTS` in `stilra-dbus`).
- **Idle and power:** ScreenSaver and portal inhibit, KMS DPMS, per-output power control, Vulkan veil, exclude veil from captures, logind suspend.

## Blocked

| Work | Waits for |
| --- | --- |
| Panel header action buttons (lock, power) | OSD + power menu merge |
| Structure moves: packages by role, src by concern | all running agents done |
| `--renderer auto` as default | Vulkan wins every bench row (stage 2) |
| KMS session, live `GAMMA_LUT`, HDR scanout, VRR, KMS timing, device-lost, explicit sync, DRM lease, disjoint YUV import, KMS input hotplug | hardware run (`hardware-test.md`) |
| File manager (`design/files/`, S3 onward) | owner |

## Done

- **Config:** readable defaults installed on first start, component blocks appended on demand, read-only validation.
- **Agent tooling:** token cuts: `just read`, `just review`, quiet build and flow output, read guard for Git, slimmer AGENTS.md, Codex compaction at 120k, lead-owned roadmap edits.
- **Qt compatibility:** xdg-output v3 startup metadata and text-input v3 focus pairs on window close.
- **Tests:** flake fixes: menu press serial, brightness gauge wait, wallpaper frame callback.
- **Panel fixes:** anchored detail collapse, Ethernet tile toggle, calendar selection clearing, outside-click dismissal.
- **Panel:** rail (clicks, installed apps, switcher, menu, tooltips, urgency), dashboard accordion (inline cards, per-app volume with icon and mute), calendar popup, sharp small text.
- **Panel system controls:** external output brightness, Night light toggle with schedule state, clickable keyboard layout indicator.
- **Screen sharing:** portal screencast/screenshot, LIVE chip, PickColor, GlobalShortcuts with approval dialog, cursor modes, data-control, primary selection.
- **GPU (decision 0003):** Vulkan renderer, effects, planes, KMS scanout and GPU targets (fake device), Vulkan KMS draw, HDR output stage with XR30/PQ scanout, zero-copy dma-bufs, udmabuf, explicit sync, device-lost fallback, YCbCr sampling.
- **Scale:** nested window at host scale (no host resample), output scale, fractional scale in wm and `stilra-wlclient`, viewporter, XWayland native scaling, window geometry, client cursors, KMS cursor plane.
- **Nested:** host-scale buffers and sharp text, live scale and resize, inner scale override, scaled input. Bench row `client_frames_nested_scaled`.
- **Outputs:** multi-output phase 1 (output list, per-output workspaces, hotplug, crossing, layer shell).
- **Outputs:** per-output scale and position, output enter/leave for surfaces and foreign toplevels, panel and wallpaper per output ([design](design/multi-output.md)).
- **Color:** vividness, brightness, night light, ICC on HDR and SDR outputs; HDR capture offer; panel color IPC.
- **Window management and input:** Shift-drag tiling preview (`window { tile-drag-key }`), animations, focus follows mouse, IME, nested desktop, input blocks, touchpad, gestures, workspace swipe, touchscreen, tablet basics, XKB layouts.
- **Session:** session lock + `lock` component, lock surface per output, captures blank while locked, lock follows XKB layouts.
- **Session:** per-output lock surfaces and hotplug, masked captures, configured XKB layouts on the lock screen.
- **Idle and power:** ext-idle-notify v2, idle-inhibit, output power, dim/lock/screen-off/suspend policy, and supervised `lock --watch` ([spec](phase1.md#idle-and-power)).
- **Protocols:** decoration, single-pixel, alpha-modifier, content-type, dialog, bell, toplevel-tag, foreign, security-context, toplevel-drag, fifo, commit-timing, DRM lease (fake), activation, cursor-shape, toplevel icons.

## Stage 2: bug fixing and performance

No new features. First known bugs and stage 1 leftovers, then performance by one ranked list.

Goal: fastest compositor, every feature on; frame budget is an alarm, not a target. Beat KWin, sway, Hyprland, niri on every comparable row (`scripts/bench/bench-competitors`). Games first: client-frame-done to photon and input to photon, p50/p99, 120 Hz, VRR on/off, 1000+ Hz mice, zero fps cost.

Method:
1. Measure per-stage latency, CPU per frame/event, RAM, GPU time, wakeups, startup, binary size at 5120x1440@120 and 1920x1080, idle and loaded.
2. Weight by frequency (`benchmarks/usage-profile.md`), rank in `benchmarks/cost-ranking.md`; missed frames and game latency first.
3. Take the top row, fix, keep wins beyond noise, one commit per change with before/after.

Stop rule (owner): per area, rounds of several tweaks; a round whose % gains summed over all metrics stay under 10 % ends the area. Rows at a proven hardware floor are excluded.

Areas to optimize: resample on GPU, SDR stage speed, night-shift kernel, staging copy, submit floor, panel repaint.

Known starting points: losing rows vs sway (CPU per callback, PSS with one client, key latency at 1920x1080); bench-overfit audit re-measure (`research/2026-12-04-bench-overfit-audit.md`); game path (newest-ready-buffer latch, repaint just before vblank, direct scanout, VRR); input path (forward each evdev batch at once, cursor plane by its own update); XWayland first start and key delivery; physical key-to-photon rig; p99-capable baselines and a regression gate.
