# Window lifecycle

## Activation

- xdg_activation_v1 tokens: unguessable, single-use, validate focus/serial, expire 10 s. Valid focuses/switches workspace; invalid sets urgency, no focus steal. Clear urgency on focus/unmap.
- Compositor launches: XDG_ACTIVATION_TOKEN except silent starts.

## Floating

- Floating retains position/size above tiles; focus raises. Mod+T toggles; Mod+Left/Right button drag moves/resizes (float first); same for client/X11 requests.
- Auto-float dialogs/fixed-size/configured apps; center dialogs on parent. First float: preferred size; later restore geometry/tile slot.
- Keep pointer offset across workspaces. Drag: tile-drag-key (Shift default) toggles preview, Escape cancels. Translucent rounded tile-preview fill (panel glass default), 1 px border-colored rim, dragged radius else 10 px. Grow/fade from dragged window, morph between zones with retile motion, fade on cancel/drop, instant with animations off; no settled frames. Release at shown slot or stay floating; manual drops can reserve columns.
- Honor size limits, keep 32 px visible. Directional focus by [geometry](behavior-intro.md#behavior); move floating window 5% of output. Drag never waits for buffer; resize allows one pending configure. Borders follow committed geometry.

## Focus indicator

- focus-indicator=context|always|off (context default), focus-indicator-style=outline|handle (handle default). Outline style active theme color while shown, inactive otherwise; handle = short active bar over the top center of the window, with no reserved outline space. Always when focused; off never.
- Context: different-window focus by keyboard (direction/workspace/cycling), click/touch/focus-follows-mouse shows ~0.9 s then fades. Hold Mod to show until release then fade. Same-window refocus does nothing; new focus resets 0.9 s without flicker. Hidden on single-window focused workspace.
- Visual only: geometry/layout/input regions/hit tests unchanged. New mark stronger than old on first frame. Configured focus motion completes transfer and timeout fade (instant if disabled). No timer/wake/frame at rest without pending deadline.

## Window states

- Minimize saves slot/geometry, removes from layout, advances focus if focused. Restore via dock, Alt+Tab or valid activation.
- Publish minimized/maximized/fullscreen for native/X11. Silent X11 activation cannot steal unrelated focus.

## Toplevel icons

- xdg_toplevel_icon_manager_v1: advertise 32/64; attempt ≤8 square SHM image copies (1–512 px), immutable after assignment. Null or empty clears. Release with toplevel. Panel gets metadata/pixels.
- Reject non-SHM or rectangular buffers. Skip unsupported or unreadable square images. If no usable image or name remains after skipping, keep the current icon.

## XWayland

- `--xwayland lazy|on|off` (lazy default): rootless server. Reserve display, restart on next connection after exit, clean sockets/authority. Nix server independent of PATH.
- Native/X11 share layout/focus/state/workspaces. Respect transient geometry, override-redirect placement and frame extents (_GTK_FRAME_EXTENTS then _NET_FRAME_EXTENTS).
- Bridge UTF-8 clipboard ≤240 KiB; native advertised MIME types. Separate primary selection; respect focus, owner lifetime, drag serial/action.
- Both ext and wlr data-control managers require [clipboard approval](behavior-config.md), independent of screen sharing. The wm-launched screenshot and portal can publish PNG clipboard images without reading selections. Focused paste remains available without approval.
- --xwayland-keys rules|none|all (rules default): unfocused key forwarding. Unless none, middle/extra buttons (BTN_MIDDLE..BTN_TASK, never left/right) over native windows also sent to Xwayland as XInput2 raw events (e.g. Discord recorder). Button only, no position/motion or core click to X window. Never locked/greeter.

## Small protocols

- wl_compositor v6, wl_subcompositor v1, wl_shm v1, wl_seat v5, wl_data_device_manager v3, xdg_wm_base v3, wl_output v4, zxdg_output_manager_v1 v3, zwlr_layer_shell_v1 v4.
- Input regions, popup grabs, data drags, xdg_toplevel_drag_v1: committed state, input serials/grabs/lifetime. Empty region passes through; null restores default.
- Privileged/test globals: eligible peers only: headless virtual pointer/fake DRM lease; XWayland shell only its server. Security-context listener lifetime/isolation.
- Server decorations. Single-pixel buffers/alpha modifiers/content type apply on commit; modal children block parent tree. Export/import handles unguessable/lifetime-bound. Toplevel tags re-resolve rules.
- Bell: configured command/optional flash, ≤1 per 100 ms.
