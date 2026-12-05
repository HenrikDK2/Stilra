# Roadmap

Behavior lives in `phase1.md`, history in git. After merge, lead alone clears the slice from **Now** and applies the slice report's `roadmap:` line to **Done**, **Next**, and **Blocked** as applicable.

| Stage | Outcome | Status |
| --- | --- | --- |
| 1 | WM and panel features | done |
| 2 | Bug fixing and performance | next: Codex cloud PR ([prompt](prompts/codex-perf-pr.md)) after the owner's live trial |
| - | High-level API phases | done |
| - | Hardware verification | owner, anytime (live trial via `~/nixos` stilra-desktop) |

## Now

| Work | Area |
| --- | --- |
| Owner live trial of the desktop | owner |

## Next (unblocked, not started)

- API leftovers: remaining native D-Bus callers (wm logind), full flow fixture unification, MPRIS growth, shared Runtime dispatch clones messages per listener, panel layer-popup setup, toolkit rectangle adoption, login lease lifecycle.
- Tooling leftovers: Cargo feature keys without a matching donor, historical rebase/timestamp validation, cold Clippy cost, leaf-edit rebuild variance.
- Files: existing 1080p viewport checksum mismatch in `bench-files`.
- File manager: AVIF thumbnails; TIFF 1/4/16-bit, CMYK, planar; phase1 thumbnail line lists TIFF/SVG.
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

- **High-level API phases:** `packages/` flattened to one folder per component (wm, panel, file-manager, greeter, polkit-auth, lock-screen, on-screen-display). Phase 1 moved app wiring into libs: shell startup, DialogCard, PasswordField and AccountMotion; Files ListView/GridView, SectionList, Breadcrumb, Menu, OperationProgress, keymap and workers; portal PipeWire transport (3,690 -> 2,414) and ReplyBus; panel AppGroups, MinuteClock and ReplyTracker; wm-x11 and wm-display became `stilra-x11` and `stilra-display`, plus `stilra-wlserver` and `stilra-trace`. Phase 2: themed `Widgets`/`Icons` facade, `ShmPool`, `Timer::registered`, shared `Region`, and `Service::connect(&runtime)` with Proxy and bus recovery. AGENTS.md: packages hold policy only.
- **Tooling 4:** flow profile codegen-units 32 (cold flow build 138.6 -> 104.8 s), lint auto-fixes formatting (warm 7.9 -> 2.6 s), mold really linked, coherent donor cache (first seeded flow 52.5 -> 1.5 s, rebase rebuild 46.4 -> 2.2 s), load-stall fixes (kms-live-session, share-launch, files-compress, greeter, panel slider, polkit).

- **File manager S9-S17, S22, flash:** grid and thumbnails (PNG, JPEG, PPM, GIF, BMP, ICO, WebP, TIFF, SVG), bookmarks editing, archive extraction and compression via `bsdtar`, devices via `stilra-udisks`, Open with and Properties, single instance with FileManager1 D-Bus activation and default dock entry, system clipboard and drag to other apps, Flash to drive (UDisks2 restore fd, write and verify, fake-UDisks flows).
- **Polkit agent:** `stilra-polkit` compact dialog (theme tokens, info toggle, identity picker), `polkit-agent-helper-1` protocol, zeroizing secret buffer, nine fake-authority flows; security review pending.
- **Greeter redesign:** original Stilra look scaled per output, multi-user row with frame-paced slide transition, Other user, per-user session.
- **Theme unify:** named themes removed; every component reads `theme {}` tokens with dark defaults.
- **Tooling push:** gate ~500 -> ~60 s (parallel stages, result cache), scoped lint 1-2 s, flow builds only needed binaries with mold, warm worktree first flow 1.15 s, bench quick 564 -> 13.4 s with `--area`, Work loop in AGENTS.md.

- **Config:** readable defaults installed on first start, component blocks appended on demand, read-only validation.
- **Agent tooling:** token cuts: `just read`, `just review`, quiet build and flow output, read guard for Git, slimmer AGENTS.md, Codex compaction at 120k, lead-owned roadmap edits.
- **Shared libs (reuse audit 1):** `stilra-mpris` Players, `stilra-ui::retained` repaint, dbus ObjectMirror + FixtureObjects, image BackdropBlur, wlclient ClientWait + BufferedSurface + Seat (wallpaper, lock, calibrate), ViewportGrid + ThemedBrush + ConfirmDialog, private_bus, ui IconButton + TimedIndicator.
- **Shared libs (services):** `stilra-network`, `stilra-bluetooth`, `stilra-upower` BatteryMonitor, `stilra-login` SessionControl, `stilra-backlight`, config WatchedConfig, ui ViewportGrid + ThemedBrush + ConfirmDialog, flow private_bus, OSD on BufferedSurface (caller lines e.g. Network 461 -> 51, SessionControl 531 -> 114).
- **Shared libs (reuse audit 2):** DirectoryEvents, scenario_deadline, CaptureDump, `surface_extension!`, `Rect::{subtract,union}`, assert_damage_pair, `AtomicWrite::private`, `Region::union`.
- **App facade:** `stilra-app` (layers/windows, scale, buffers, keys, `App::attach(service)`, LayerViews, LockViews, NamedView, `run_until`, Pulse LazyClient, settings/menu/timer/startup/headless helpers, `stilra_ui::RegionSelection`), calibrate and wallpaper ported, 1080p cold first commit p99 7.3 -> 5.0 ms ([design](design/app-api.md)).
- **Panel on `stilra-app`:** Runtime, LayerViews, adapters; main 324 -> 138 lines.
- **Apps on `stilra-app`:** OSD (setup 240 -> 30 lines; `Overlay::menu`, `TimedOverlay`, typed `CommandSocket`, `Runtime::mailbox`), lock (1352 -> 716 lines; `Runtime::run_lock`, lock painting and watching; session-lock first frame p99 8.4 -> 6.5 ms), portal picker (6088 -> 5542, NamedView + RegionSelection, reopen 8 -> 1 call).
- **Tests:** parser allocation cap (`AllocationProbe`, `AllocationCap`), PipeWire shm readers; `outputs-wallpaper` flake (private config, per-surface paint wait); `lost-import` one session, 330 -> 193 ms.
- **Tests:** flow gaps: 34 of 42 untested `phase1.md` behaviors covered ([audit](research/2026-12-05-flow-coverage-gaps.md)); fixed portal streams stopping on output hotplug, wallpaper solid fallback after playlist end, toplevel icons kept after teardown.
- **Stage 2 Vulkan startup:** load only the render node's Vulkan driver (direct driver loading, fallback to stock enumeration): idle startup 190 -> 105 ms, no lavapipe/dzn mappings (+7536 B).
- **Stage 2 capture (#8, closed at -7.8%):** portal job allocation per frame removed (-5472 B); rotated capture rows measured; narrow Vulkan ring passes rejected (ring +150/+250 µs targets open).
- **Stage 2 GPU resample (#5, round 1):** scale-1.5 commit p99 -12 to -19% (5120x1440 Vulkan 50.2 -> 40.5 ms), exact frames, -112 B.
- **Stage 2 XWayland (#10, area closed at 4.4% round):** profiled cold start and warm keys (warm X key p50 ~40 µs); no code kept.
- **Stage 2 swipe (#4, area closed at 1.2% round):** skip background clear under opaque slide pixels; software compose p50 348 -> 217 µs (1080p), 2104 -> 1259 µs (5120x1440); exact pixels; +336 B accepted. Vulkan damage union: 5120x1440 compose p99 5.82 -> 5.28 ms, misses 128 -> 98.5 per 1000 (+864 B).
- **Stage 2 resize (#2, round 2, area closed at -15.44% signed round):** SHM unmap retired off the main thread: 5120x1440 commit delivery 11.45 -> 0.40 ms; cold blur 233.6 -> 145.3 ms (contiguous-row accumulation); resize p99 -10.6 to -30.4%; one worker wake per large release; exact frames (+8680 B).
- **Stage 2 GPU resample (#5, area closed at +2.29% round 3):** Vulkan uploads scaled SHM at native size and filters at draw: scaled commit p99 11.19 -> 4.21 ms (1080p), 34.78 -> 4.35 ms (5120x1440); max RGB delta 1 (+5032 B). Round 3 staging trial dropped (uploads already damage-staged); wide tail source unresolved.
- **Stage 2 software ICC (round 1, +40.8%):** exact SDR interpolation cache: 1080p full-damage p99 17.55 -> 15.34 ms, 5120x1440 68.0 -> 62.4 ms (pinned 2-CPU runs); exact frames; 1.13 MiB per active profile (-376 B).
- **Stage 2 renderer comparison:** 86 paired rows; software stays default; Vulkan loses idle startup (104 vs 58 ms) and effects-off commit p99 (3.35 vs 1.77 ms at 1080p); game rows tie; ICD selection and cold SHM release kept ([report](benchmarks/2026-12-05-s2-renderer-comparison.md)).
- **Stage 2 re-measure:** cost ranking at 8.33 ms budget, paired vs sway, KWin, nested Hyprland ([ranking](benchmarks/cost-ranking.md)).
- **Greeter:** own greetd greeter, shared sign-in UI with lock, `services.stilra.greeter.enable`; live acceptance pending (owner).
- **Tooling speed 2:** flow suites queue per physical core (overruns 63 -> 2 per 100 under contention), 10k fixture on tmpfs (470 -> 304 ms).
- **Live login session (placeholder):** `stilra-session` starts single-output KMS from a display manager or TTY; logind device access, VT switch reacquire, 10 s first-frame watchdog, Ctrl+Alt+Backspace. Hardware acceptance pending (owner).
- **File manager S8:** file operations, in-app Ctrl+X/C/V cut, copy and paste.
- **Tooling speed:** fullscreen-close flake fixed (asserts first completed repaint after disconnect); last-hour cost: failed checks 1758 of 5794 s.
- **License:** PolyForm Noncommercial 1.0.0 with required notice.
- **File manager S1-S7:** standalone `files` app (list, navigation, filter, path bar, live theme, watched folders, worker lanes, sidebar, menus, terminal launch); 1080p start 103 ms, navigation 10.2 ms, zero idle wakes. Misses: startup, wide navigation, wide scroll p99.
- **performance.md generic:** single source (phase1 rules, threads/GPU decisions, bench practice folded in), 9 generic principles, 734 words, lint cap 900.
- **Token savings:** agents message only for decisions/handoff, long waits, batched reads, 8 KiB output guard, one-line `lead-merge` with branch cleanup, `just bench-help`, `invalid` flow split, project-scoped Codex tool trim; saved phases (`perf-phase`, `tooling-speed`, `token-audit`).
- **performance.md short form:** 4,276 -> 1,000 words of one-line rules, bench methods moved to the benchmark guide; lint caps 1,200 words, long bullets, tables and before/after numbers.
- **Stage 2 underlay repaint (area closed at -0.93% round 2):** round 2 trials reverted; paired `bench-underlay` kept. Fullscreen restore copy remains.
- **Stage 2 underlay repaint (round 1, +21.91%):** fullscreen underlay pixels reused under layer scrims: software picker p50 4.72 -> 2.78 ms (1080p), 9.24 -> 5.38 ms (5120x1440); exact frames; idle wakes 0 (+208 B).
- **Stage 2 blur (area closed at +8.78% round 2):** row fallback and wallpaper fade blur off-thread: software fade p99 28.3 -> 4.6 ms, late frames 75 -> 0 (1080p); 103.8 -> 16.0 ms, 73 -> 30 (5120x1440); settled pixels exact (+2712 B).
- **Stage 2 blur prewarm:** static wallpaper blur builds off-thread: software cold compose 49.5 -> 9.1 ms (1080p), 170.4 -> 31.9 ms (5120x1440); Vulkan unchanged (prewarm off); settled pixels exact (+13,992 B).
- **Stage 2 Vulkan idle memory:** release cold SHM pages after the first Vulkan import: idle PSS 73.3 -> 65.6 MiB (1080p), 114.8 -> 95.3 MiB (5120x1440), key p99 unchanged (+408 B).
- **Stage 2 layer composition (area closed at +4.73% round):** SIMD translucent solid scrim rows: software fresh OSD p50 22.4 -> 5.1 ms, picker 14.3 -> 2.0 ms at 5120x1440; exact pixels (+176 B).
- **Stage 2 XWayland cold start (area closed at 4.25% round):** cold connect-to-map 57.6 ms; lazy start and FD readiness already in place; no wm-side code kept (stock Xwayland lacks compiled-keymap input; disabling GLX breaks clients).
- **Stage 2 resize (#2, round 1):** profiled per stage; no code kept; client SHM writes dominate; unpaired runs too noisy.
- **Tests:** `invalid` split into four flows (548 -> 256 ms); `panel-outside-click` waits for compositor frames (popup vs panel frame-ready race).
- **Stage 2 color (#3, #6):** software night shift 60 -> 2.1 ms at 1080p (214 -> 10 ms at 5120x1440), software ICC 19.8 -> 10.2 ms at 1080p (2 threads, packed quantization), exact pixels; +1728 B accepted.
- **Stage 2 key delivery (closed):** 1080p key p50/p99 wm 22.9/36.8 µs vs sway 23.4/37.4 µs in 8 clean pairs; earlier gap was load noise. Leftover: one 384 B allocation per key turn.
- **Stage 2 game path (#1, closed):** flip timing, missed-refresh counts, key-driven redraw bench rows; loaded 5120x1440 misses are late client commits; 1 ms repaint lead kept (+1.75% round). Key-to-flip under load is one refresh (8.27 ms) once the client damages only what changed; fake-flip timestamps fixed (flips never predate submission); `bench-layer-callback`, `--input-trace`. Fake KMS clock works with Vulkan; Vulkan full-damage game 82.8 vs 77.4 fps software (+1224 B).
- **Stage 2 app first frames (area closed):** p99 at 5120x1440: calibrate 18.1 -> 7.3 ms, OSD 30.6 -> 2.3 ms, picker 28.4 -> 8.5 ms, thumbnail 13.7 -> 5.9 ms; single-pixel buffers drawn as solid rects (software solid 12.2 -> 4.4 ms); layer subsurfaces inherit layer stacking (+3472 B accepted). Picker reopen 7.4 -> 5.0 ms via one cached SHM slot with 30 s idle expiry (idle PSS back to baseline). Cold picker 8.5 ms left (font/masks, SHM copy).
- **Stage 2 panel (#7, area closed at 4.9% round):** geometry paint p99 113-134 µs (target 250), slider focus p99 ~64 µs (was 2.3 ms), 0 idle wakeups in 10 s; shared `Painter` clipping.
- **Screen sharing:** `hide-notifications` holds panel toasts until the last share ends (`wm_panel_v1` v7), per-app picker preselect, input regions honored for click-through; capture ring (`border = yes`) on output, crop and direct window shares; portal window (toplevel) source with restore.
- **Structure:** panel (58 files) and portal (45 files) src grouped by concern; package crates grouped by role with component owner lookup (785 files), shared crates in six library layers (578 files).
- **Stage 2 prep:** baselines at 1080p and 5120x1440 (`docs/benchmarks/`) including headless GPU DMA-BUF import, update and plane planner rows, cost ranking, `just bench-stage2`, `bench-gate`, `bench-round`.
- **Tests:** parser robustness (`stilra_test::robustness`, `just robustness`) on config, D-Bus, PipeWire, keymap, ICC, image, SVG: no failures. Teardown flows: screensaver and input-method disconnect, primary-select owner death, capture teardown on hotplug.
- **Docs:** spec drift fixed (config, protocols, panel, OSD, lock, architecture, KMS); stale design docs removed.
- **Tests:** flake fixes (lock outputs, swipe, ethernet collapse, rail geometry). Default flow budgets pass under agent load (optimized test builds, shared fonts, capped workers); `bench-panel` icon readiness.
- **Shell:** dashboard Lock and Power buttons, OSD layout-change popup, initial Caps Lock state.
- **Screen sharing (outputs):** per-output capture sources at output scale, picker with output previews.
- **Outputs:** all eight transforms (render, input, touch, capture upright, nested presentation, KMS rotation dry run).
- **Structure:** wm src grouped by concern (67 files) and protocol handlers by family (97 files) ([plan](design/structure-moves.md)).
- **Tests:** stock resize bench waits for resized frames (`bench-resize-frames` flow).
- **Color:** KMS `CTM` + `DEGAMMA_LUT` (dry run), cached A2B/B2A ICC LUTs (Vulkan), 10-bit PQ portal streams.
- **Qt compatibility:** xdg-output v3 startup metadata and text-input v3 focus pairs on window close.
- **Tests:** flake fixes: menu press serial, brightness gauge wait, wallpaper frame callback.
- **Panel fixes:** anchored detail collapse, Ethernet tile toggle, calendar selection clearing, outside-click dismissal.
- **Panel:** rail (clicks, installed apps, switcher, menu, tooltips, urgency), dashboard accordion (inline cards, per-app volume with icon and mute), calendar popup, sharp small text, Bluetooth pairing and device controls, microphone controls, slider keyboard focus, flows for calendar scroll/cards/icons/glyphs/wheel cycling/X11 urgency, incremental repaint on stable-geometry workspace switch.
- **Panel system controls:** external output brightness, Night light toggle with schedule state, clickable keyboard layout indicator.
- **Screen sharing:** portal screencast/screenshot, LIVE chip, PickColor, GlobalShortcuts with approval dialog, cursor modes, data-control, primary selection, shortcut management with search, Num Lock LED, stream-scaled cursor, metadata cursor slot, portal overlay integer-scale fallback.
- **GPU (decision 0003):** Vulkan renderer, effects, planes, KMS scanout and GPU targets (fake device), Vulkan KMS draw, HDR output stage with XR30/PQ scanout, zero-copy dma-bufs, udmabuf, explicit sync, device-lost fallback, YCbCr sampling, GPU captures, YUV overlay planes (fake device), bottom-sited chroma, tuned SDR on GPU, GPU-only dma-buf cursors.
- **KMS (fake device, dry run):** per-connector VRR (`vrr auto` for fullscreen games), vblank timestamps with 1 ms repaint lead, input hotplug, pause/resume, device-lost fallback; owner confirm steps in `hardware-test.md`.
- **Scale:** nested window at host scale (no host resample), output scale, fractional scale in wm and `stilra-wlclient`, viewporter, XWayland native scaling, window geometry, client cursors, KMS cursor plane, XSETTINGS and X cursor size, frame-aware X resize, `wm-calibrate` at scale.
- **Nested:** host-scale buffers and sharp text, live scale and resize, inner scale override, scaled input. Bench row `client_frames_nested_scaled`.
- **Outputs:** multi-output phase 1 (output list, per-output workspaces, hotplug, crossing, layer shell).
- **Outputs:** per-output scale and position, output enter/leave for surfaces and foreign toplevels, panel and wallpaper per output, workspace group per output, per-output damage and frame pacing, nested host window per output, per-output `hdr`, KMS layout planning (dry run) ([design](design/multi-output.md)).
- **Shell:** OSD popups, power menu, media keys, shared Pulse client.
- **Color:** vividness, brightness, night light, ICC on HDR and SDR outputs; HDR capture offer; panel color IPC.
- **Window management and input:** Shift-drag tiling preview (`window { tile-drag-key }`), animations, focus follows mouse, IME, nested desktop, input blocks, touchpad, gestures, workspace swipe, touchscreen, tablet basics, XKB layouts, logical relative pointer, finger-follow swipe, tap-drag/thumb/click areas, tablet pads and tools, `gestures` config.
- **Session:** session lock + `lock` component, lock surface per output, captures blank while locked, lock follows XKB layouts.
- **Session:** per-output lock surfaces and hotplug, masked captures, configured XKB layouts on the lock screen.
- **Idle and power:** ext-idle-notify v2, idle-inhibit, output power, dim/lock/screen-off/suspend policy, and supervised `lock --watch` ([spec](phase1.md#idle-and-power)); fingerprint unlock, logind `Inhibit` fd and suspend, ScreenSaver/portal inhibit, DPMS (dry run), per-output power, Vulkan veil excluded from captures.
- **Protocols:** decoration, single-pixel, alpha-modifier, content-type, dialog, bell, toplevel-tag, foreign, security-context, toplevel-drag, fifo, commit-timing, DRM lease (fake), activation, cursor-shape, toplevel icons, drag icons, keyboard/touch grabs, synced subsurface trees, bell flash, sub-1 % alpha, inline single-pixel buffers.

## Stage 2: bug fixing and performance

No new features. First known bugs and stage 1 leftovers, then performance by one ranked list.

Goal: fastest compositor, every feature on; frame budget is an alarm, not a target. Beat KWin, sway, Hyprland, niri on every comparable row (`scripts/bench/bench-competitors`). Games first: client-frame-done to photon and input to photon, p50/p99, 120 Hz, VRR on/off, 1000+ Hz mice, zero fps cost.

Method:
1. Measure per-stage latency, CPU per frame/event, RAM, GPU time, wakeups, startup, binary size at 5120x1440@120 and 1920x1080, idle and loaded.
2. Weight by frequency (`benchmarks/usage-profile.md`), rank in `benchmarks/cost-ranking.md`; missed frames and game latency first.
3. Take the top row, fix, keep wins beyond noise, one commit per change with before/after.

Stop rule (owner): per area, rounds of several tweaks; a round whose % gains summed over latency, CPU, RAM, GPU and wakeups stay under 10 % ends the area; binary size never counts. Rows at a proven hardware floor are excluded.

Areas to optimize: capture ring while sharing (lavapipe p99 +181 µs at 1080p, +1254 µs at 5120x1440; `capture/indicator.rs`, `vk/display_overlay.rs`, `bench-capture --ring`), resize at 5120x1440 (p99 97.6 ms effects off, 113 ms on; ranking in `benchmarks/cost-ranking.md`), rotated wlr capture at 5120x1440 (p99 1.1 ms), resample on GPU, staging copy, submit floor, swipe preview under load (round 2 running).

Known starting points: fixed-refresh KMS p99 at 5120x1440 swings 15-33 ms on the fake device (game path, first); losing rows vs sway (CPU per callback, PSS with one client, key latency at 1920x1080); bench-overfit audit re-measure (`research/2026-12-04-bench-overfit-audit.md`); game path (newest-ready-buffer latch, repaint just before vblank, direct scanout, VRR); input path (forward each evdev batch at once, cursor plane by its own update); XWayland first start and key delivery; physical key-to-photon rig; p99-capable baselines and a regression gate.
