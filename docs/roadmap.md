# Roadmap

See the [behavior specification](behavior.md). After merge, lead alone clears the slice from **Now** and applies the slice report's `roadmap:` line to **Done**, **Next**, and **Blocked** as applicable.

## Now

| Work | Area |
| --- | --- |
| Owner live trial of the desktop | owner |
| Hardware verification, anytime (live trial via `~/nixos` stilra-desktop) | owner |

## Next (unblocked, not started)

- API leftovers: remaining native D-Bus callers (wm logind), full flow fixture unification, MPRIS growth, shared Runtime dispatch clones messages per listener, panel layer-popup setup, toolkit rectangle adoption, login lease lifecycle.
- Tooling leftovers: gate per-package feature builds (workspace feature unification hid osd/panel breakage that only `nix build` caught), Cargo feature keys without a matching donor, historical rebase/timestamp validation, cold Clippy cost, leaf-edit rebuild variance.
- Bench tooling: default every area to 5120x1440 and drop 1920x1080 and multimonitor rows (`scripts/bench/bench_suite.py` `NARROW`, `bench_area_apps.py`, `bench_components.py`, per-area scripts); after the 2026-12-08 audit hands off.
- Files: existing 1080p viewport checksum mismatch in `bench-files`.
- File manager: AVIF thumbnails; TIFF 1/4/16-bit, CMYK, planar.
- Input latency (closed at -1.63%): wide key p99 65 us and motion p99 71 us vs sway-pixman 34 / 40 us; 1080p at parity.
- Input smoke fixture: `NameError: input_absolute_mouse` in `scripts/fixtures/input_flow.py`.
- Owner live checks: VPN wired activation, soft-reboot freeze on RX 7900 XTX, Plasma session free of Stilra logs; Look adapter incompatibility and Paseo dma-buf modifier if they recur; 5120x1440 upload/setup 20 ms compose.
- UI leftovers: launch feedback for LookApp and untokened external launches, X11 startup-ID journey; text-input-v3 preedit in toolkit clients; elevated ownership change in Properties (VM); live OpenVPN activation with the full NetworkManager plugin (VM).
- VM: session-target scope teardown for detached launches (VM runs timed out at greetd udev ping before login).
- VM: foot SIGSEGV in `wayl_win_destroy` on Vulkan wide windows, then full no-arg `just vm-test`.
- Profiler follow-ups: input overhead +8.7% p99 (per-lane Mutex), input causality, wake/scheduler/capture attribution, KMS/nested validation.
- NetworkManager agent: KWallet secret import (Plasma-saved VPN secrets must be re-entered once).
- Flash to drive: security review (Polkit prompt flow, device identity during authorization, protected-disk detection on real hardware).
- Later performance areas: wide cold frame, ICC round 2, Vulkan effects-off compose, callback CPU vs sway, wide game cadence under load, wide game key-to-flip, wide effects drag and fade (`benchmarks/cost-ranking.md`).
- Performance open after the 2026-12-06 stop round (resume with the profiler's live data first):
  - Software paths over 8.33 ms: wide drag 23.0 ms p99, wide 1.5x video 13.5 ms, animations at both sizes, ICC 23 ms at 1080p (three LUT trials lost).
  - Vulkan output cadence p99 about 9 ms on both outputs (multi-output); a shared canvas/fence and full 10240x1440 canvas resize on replug.
  - RAM: compositor software canvas and SHM, KMS/nested texture retirement, greeter/lock/Files/polkit PSS; Vulkan churn PSS above the 3 MiB retention gate.
  - Energy: wide slideshow trial held (+68% PSS), long-period panel/service wakeups, opaque callback occlusion gate (covered/expose + capture-pacing steps).
  - Startup: Firefox 1.39 s and launcher 0.76 s cold; editor, lock and greeter top component starts.
  - Capture: GPU-native export without the ring copy; wide Vulkan capture latency.
  - Panel/Files/swipe: Files redraw attribution, default viewport cost, panel hover variance, swipe Vulkan cadence (round 1 rejected).
  - Components: editor on merged PNG path, then lock and greeter; MPRIS bus batching.
  - Cadence: real RTKit grant and the host-starved credit lack a positive live sample.
  - Tooling: five-pair cold gate baseline.

- Upstream Wayland dispatch epoll `Vec` (384 B per key turn).
- Upstream Xwayland: compiled-keymap input and deferred GLX probing (cache trial 57.6 -> 46.4 ms cold map, needs patched Xwayland).


## Blocked

- Exposing tray selection to assistive technology requires toolkit accessibility nodes and a protocol bridge.
| Work | Waits for |
| --- | --- |
| Files view persistence (flow gap) | file manager |
| Flow gaps: Caps Lock LED, HDR restore, DRM copy fences, touchscreen hotplug, resource measurement | owner hardware run |
| Live KMS acceptance (`tty-check`; agents gated by `--dry-run`) | owner hardware run |
| KMS session, live `GAMMA_LUT`, HDR scanout, VRR, KMS timing, device-lost, explicit sync, DRM lease, disjoint YUV import, KMS input hotplug | hardware run (`hardware-test.md`) |

## Done

- Restored the standalone Image Viewer and its launcher entry. Files opens images in its embedded viewer when no explicit MIME default takes precedence.
- Packaged Xwayland with the compositor. Steam reached sign-in on both headless renderers with a minimal session PATH.
- Native tray popovers open at their rail controls, keep details collapsed on reopen and share controls with Dashboard. LIVE uses the frosted sharing and permissions surface.
- Fixed a compositor panic during Wayland subsurface creation. Audited related constructors and corrected six more handlers so request errors stay local to the client.
- Audited coding rules across 57 crates. Files and panel dispatch actions by identity, and compositor replay carries explicit surface updates. Physical KMS and deferred input-region clearing still need dedicated coverage.
- Files Details columns resize by dragging their header edges and restore saved widths on restart.

- External applications can open files, save files and choose folders through the native Files picker using the desktop portal.

- Desktop reuse audit implemented. Portal and editor share file URI and atomic PNG publication helpers where applicable. Files uses shared text clipboard policy, panel and OSD use common Pulse conversions, capture paths share cursor pixel spans, and RAM benchmarks use the profiler’s memory-map parser.

- Screenshot saves in one click. Save As opens Files directly when installed. Standalone Save works without Files.
- Super+M toggles the default microphone and shows confirmed mute state in a frosted corner indicator.
- Native Files picker supports single files, multiple files and destination folders through the shared desktop API.
- Desktop security review: PAM enforces unlock and account policy, production credential helpers and capture consent are constrained, and restricted clients cannot control output power.
- Dashboard shows battery, live CPU and RAM with grouped native spacing.

- Reduced Files scroll-to-present time and released screenshot editor memory while serving the clipboard.
- Reduced software fractional-resampling CPU with exact packed coefficients and SIMD-order masks.

- Caps Lock changes case without a desktop popup.

- Desktop RAM: measured memory by session phase, reduced greeter paint buffers and retained wallpaper memory. Files peak memory and panel font residency remain open.

- Firefox software resize reuses DMA-BUF backing and copies contiguous rows in bulk. Wide median apply time fell from 7.332 to 4.260 ms; end-to-end tail gain remains unconfirmed.
- Dock supports end drops, persists pins and shows compact live window previews.
- Raising a floating window repaints its overlap on hover and Alt+Tab. Paseo-specific layout remains unverified.
- Tray buttons open individual dashboard sections. Chevron and Super+S open the full dashboard.
- Callback-only presentation pacing lets ready redraws reach the same refresh. Direct DRM confirmation remains pending.
- Window management and input: tiling, floating, drag previews, animations, focus policies, gestures, tablet, touchscreen, IME and XWayland.
- Outputs and color: per-output workspaces, scale, transforms, hotplug, nested outputs, HDR, calibration, ICC and night light.
- Rendering and KMS: software default, Vulkan effects, DMA-BUF, explicit sync, scanout, plane targets and device-loss fallback.
- Screen sharing: portal and direct capture, source selection, capture ring, cursor modes, permissions, notification hold, screenshots, PickColor and GlobalShortcuts.
- Shell: panel, dashboard, calendar, media and system controls, OSD, polkit, greetd greeter, lock and idle power policy.
- Files: list and grid, thumbnails, bookmarks, archive operations, removable drives, clipboard and drag, FileManager1 activation and image flashing.
- Shared APIs: shell client facade, GUI, services, platform and protocol libraries; component crates own app policy.
- Tooling: scoped lint, cached builds, named headless flows, parser robustness and paired benchmark gate.
- Live trial fixes: greeter exec, mouse, shm, polkit, local logs and crash files, evdev roles, login env and shell, Look rendering (software dma-buf copy), dark Sunity cursor default, Firefox dma-buf release, session teardown, portal-only screenshare picker, Alacritty default with KDE blur, Chromium RGBA dma-bufs, local KMS swapchain repair damage (drag lag), square edge-flush panel, aspect-based default layouts (3-column on 32:9), PipeWire buffer reset on window resize, journey load flakes, Files executable/AppImage launch, informational session teardown logs, panel presses kept through clock ticks, KMS page flips for callback-only frames without standalone vblank, NixOS-driver VM journey up to fractional lock, screenshots leave LIVE off, any XKB layout (dk) with system default, instant discrete workspace switches, Shift-drag zone-only preview and layout drop slot, private test/dev state (no owner log writes), dual-protocol blur fix, NetworkManager secret agent (Secret Service + native prompt), Files AppImage icons, windows retile journey race, OpenVPN saved-secret reuse with one challenge per attempt, portal activation via graphical-session target, Xwayland `-nolock` warning, Stilra-only activation and logs (no Plasma-session leaks), greeter recovery from late DRM outputs and same-kernel soft reboot (netlink uevents, no libudev).
- Performance stop round (2026-12-06), p99 before -> after:
  - Drag blur: 1080p software drag 58 -> 11.7 ms, wide 72 -> 23 ms (4 rounds).
  - Video: software 1.5x scale 22.0 -> 7.0 ms at 1080p, 25.9 -> 13.5 ms wide; exact SIMD with runtime dispatch.
  - Capture: wide software screenshot PNG 1017 -> 382 ms; wide Vulkan share 136 -> 66 ms.
  - Wallpaper decode 33 -> 3.2 ms (124 -> 9.4 ms wide); MPRIS dispatch about 5x faster; editor annotate 12.3 -> 8.6 ms.
  - RAM: screenshot peak PSS -12 to -49 MiB; greeter 39 -> 32 MiB.
  - Latency: Vulkan cursor GPU time -88% with fake KMS cursor-plane flips.
  - Multi-output: per-output headless clocks, mixed 120/60 Hz, wallpaper replug mode fix.
  - Animations: fewer missed periods, wide swipe CPU -24%.
  - Drag cadence: RTKit SCHED_RR request with nice fallback; journey credits only host-starved misses across all wm threads.
  - Fixes: frame callbacks released on surface death; screenshot Save As race; Vulkan close-surface upload.
  - Bench and tooling: per-pair-only slot claims, XWayland/color/idle/energy/churn/startup/components/shell/multimonitor rows, refreshed cost ranking.
  - Closed below the stop rule: game, compose, resize, input, xwayland, color, idle, shell apps, tooling.
- Live-trial perf (2026-12-06): Chromium SDR dma-buf zero-copy on Vulkan (wide present p50 58 -> 8.3 ms, readbacks 118 -> 0); Vulkan screencast damage-bounded readback (RADV typing CPU/frame 28.9 -> 0.32 ms 1080p, 98 -> 0.30 ms wide); software 1.5x video p99 8.4 -> 3.1 ms wide; ICC p99 31.9 -> 26.7 ms wide; wallpaper resampling CPU -55%; replug p99 -20 to -35%; Vulkan dual-output cadence p99 9.7 -> 8.9 ms; sandbox profiling (`WM_PROFILE`).
- Owner UI round (2026-12-06): adaptive panel rail (column, grid at 8+ items, no inner tray box, full-color tray icons), shared tooltip/list choice/checkbox/drag feedback/menu rows, shared frost on every translucent shell surface (opaque fallback; software wide calendar +3.9 ms p50 while open, 0 idle cost), running AppImage icons in dock and tray, apps launched from Files and dock survive their launcher (per-app scopes), Files drag feedback and permanent delete, screenshot Copy closes the editor, minimize/restore, design docs refreshed to shipped UI, Files Properties (General/Permissions/Details/Storage, multi-selection), Files header list/grid toggle with slide, per-view zoom, Inter, sort chevron and Files font-index fix (main-thread CPU per navigation 15.5 -> 8.8 ms wide), dock launch pulse (1.2% core software while pulsing, 0 idle), dock live window previews (focus across workspaces, minimized restore, hover-close, 0 idle cost), one-form VPN/802.1x/Wi-Fi secret prompt with polkit full footer at fractional scale, shared text field with caret/selection/clipboard on every input.
- Owner UI round 2 (2026-12-06): focused outline defaults to accent; dock restore after rail reflow; dock previews stay open across the rail margin (300 ms grace); rail 4/8 px rhythm, full-width frost, AppImage art in launch pulse; Properties cards, owner/group search dropdowns, middle-ellipsis path, no close button; shared opaque context menus with MIME-default open and Set as default; dock drag-to-pin (Files, Firefox, AppImage) and reorder with insert gap; screenshot Options popover (Delay dropdown, Cursor switch, Save location) and first-press drag fix; Files grid pitch, list row selection, neutral drag stack, Fluent breadcrumb, `$HOME`/XDG path expansion; per-package build check in `just check` (45/52 -> 52/52); Files Modified fits Today/short dates; dock launch pulse soft fill + 4 px bounce; RAM: GTT 36.5 -> 4.5 MiB, lazy canvas 28 -> 0 MiB; Chromium SDR surfaces map reference white relatively on both renderers and HDR copier (Paseo dim (26,46,67) -> (39,70,102)), Vulkan zero-copy kept.
- Owner UI round 3 (2026-12-07): whole-row ScreenCast picker (3×3 initial view, row-snapped scroll, filter at 7+, aspect-fit previews, Options aligned to grid, keyboard-only focus rings); VPN Cancel tears down activation, prompt yields focus and moves by heading; rail media opens Quick Settings media card, card focuses player window; widget consolidation into `libs/toolkit/ui` (Panel 2698 -> 2416, Files 1898 -> 1847, Capture 966 -> 922, OSD 88 -> 65 caller lines); profiler collector with loss-aware scenario, paired gate, F12 partial and exit tails; dock pulse and profile-wrap journey flakes fixed; design language doc with named principles.
- Compose round 1: wide software workspace compose p99 42.4 -> 4.9 ms, 1080p 8.0 -> 1.6 ms, pixels unchanged, -1.8 KB.
- Performance references: [cost ranking](benchmarks/cost-ranking.md) and [renderer baseline](benchmarks/2026-12-05-s2-renderer-comparison.md).

## Bug fixing and performance

No new features. First known bugs and WM and panel leftovers, then performance by one ranked list.

Goal: fastest compositor, every feature on; frame budget is an alarm, not a target. Beat KWin, sway, Hyprland, niri on every comparable row (`scripts/bench/bench-competitors`). Games first: client-frame-done to photon and input to photon, p50/p99, 120 Hz, VRR on/off, 1000+ Hz mice, zero fps cost.

Method:
1. Measure per-stage latency, CPU per frame/event, RAM, GPU time, wakeups and startup at 5120x1440@120, idle and loaded.
2. Weight by frequency (`benchmarks/usage-profile.md`), rank in `benchmarks/cost-ranking.md`; missed frames and game latency first.
3. Take the top row, fix, keep wins beyond noise, one commit per change with before/after.

Advance to the next ranked area when the current one closes with a verified gain, decisive rejection or attribution limit; see [performance workflow](coding-guidance.md#workflow).

Areas to optimize: capture ring while sharing (lavapipe p99 +181 µs at 1080p, +1254 µs at 5120x1440; `capture/indicator.rs`, `vk/display_overlay.rs`, `bench-capture --ring`), resize at 5120x1440 (p99 97.6 ms effects off, 113 ms on; ranking in `benchmarks/cost-ranking.md`), rotated wlr capture at 5120x1440 (p99 1.1 ms), resample on GPU, staging copy, submit floor, swipe preview under load (round 2 running).

Known starting points: fixed-refresh KMS p99 at 5120x1440 swings 15-33 ms on the fake device (game path, first); losing rows vs sway (CPU per callback, PSS with one client, key latency at 1920x1080); game path (newest-ready-buffer latch, repaint just before vblank, direct scanout, VRR); input path (forward each evdev batch at once, cursor plane by its own update); XWayland first start and key delivery; physical key-to-photon rig; p99-capable baselines and a regression gate.
