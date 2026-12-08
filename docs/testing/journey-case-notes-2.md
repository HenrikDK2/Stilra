# Case notes — part 2

- `panel-dashboard` (continued): six-window preview grid with real aspect-fit images, keyboard focus, wheel/scrollbar, activation and close controls.
- `webrtc-share`: resize renegotiation and resumed PipeWire frames; fractional-scale 12-window picker, filter, keyboard focus and scroll, source/region selection and cancellation. Verify monitor damage, cursor metadata/pixels, Stop across clock tick, long-name tips, saved permissions and revocation.
- `portal`: output-power global visible to normal peers, not sandboxed peers.
- `lock`: fingerprint match still requires PAM account success; masked text at fractional scale and after Vulkan loss; logout closes Files, diagnostic summary excludes old warning.
- `dmabuf-rgba`: Chromium AB24 system/GPU buffers across wide/fullscreen/windowed fractional outputs; compare SDR/HDR SHM colors, cadence and upload/import/readback behavior. Test in-place Vulkan sampling and software/HDR copier fallback; lavapipe SHM without readback.
- `logs`: sandbox rejects host log directory inside writable build mount.
- `launcher`: stock/custom bindings, legacy Look config, external Look/Fuzzel when installed, quarter-height placement across scales/sizes, hidden-file exclusion, Steam/XDG folders, parent-path ranking and usage, typo correction, icons/thumbnails, MIME open, keyboard/pointer editing, arithmetic copy and focus restoration. Check ext/KDE blur compatibility.
- `windows`: hardware Vulkan drag at 5120×1440, scale 1.15; isolate timing, measure damage/compose/fake flips and scheduler starvation. 95% cadence target excludes only observed starvation; `WM_TEST_KMS_DRAG_STALL_MS=20` must fail. Verify callback-only and independent DMA-BUF redraw on same refresh, stage records after logout.
- `windows`: full outlines and accent reload, layout cycling, no stray pixels, animated blur vs settled geometry, focus/stacking and Alt+Tab, close during animation. Verify fractional gaps and Shift-drop previews, drag/nudge, wide centered vs standard master-stack and explicit override.
- `windows`: reverse-order tile reservations, missing/late apps, silent map, native reclaim, XWayland slot, lifting/reclaim and ordinary layout after close. Silent X11 activation marks urgent without stealing workspace/focus.
- NetworkManager secrets and Dashboard: frosted VPN, calendar and notification suppress striped backdrop on both renderers at 1.15. Calendar checks clock gap, corners, month/day navigation, ISO weeks, focus restoration, Dashboard handoff and reversal.
- `files-trash`: Properties, sidebar, marquee, drag and empty-Trash frames; capture tour `details-rest`, `details-header-hover`, `details-sidebar-drag`, `grid` across scales; non-1.15 variants run tour without scale-specific assertions.
