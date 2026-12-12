# Activation
- xdg_activation_v1 tokens: unguessable, single-use, focus/serial validated, expire 10 s. Valid focuses/switches workspace; invalid sets urgency without stealing focus. Clear urgency on focus/unmap.
- Compositor launches get XDG_ACTIVATION_TOKEN except silent starts.

# Floating
- Float retains position/size above tiles; focus raises. Mod+T toggles; Mod+Left moves, Mod+Right resizes (float first); same for client/X11 requests.
- Dialogs/fixed-size/configured apps auto-float; center dialogs on parent. First float preferred size, later restore geometry/tile slot.
- Keep pointer offset across workspaces. Drag: tile-drag-key (Shift default) toggles preview, Escape cancels. Translucent rounded tile-preview fill (panel glass default), 1 px border-colored rim, dragged radius else 10 px. Grows/fades from dragged window, retile-morphs zones, fades on cancel/drop, instant with animations off; no settled frames. Release at shown slot or stay floating; manual drops can reserve columns.
- Honor size limits, keep 32 px visible. Directional focus by geometry; move float 5% of output. Drag never waits for buffer; resize one outstanding configure. Borders follow committed geometry.

# Focus indicator
- focus-indicator=context|always|off (context default), focus-indicator-style=outline|handle (handle default). Outline style active theme color while shown, inactive otherwise; handle = short active bar centered in top border, inactive outline. Always when focused; off never.
- Context: different-window focus by keyboard (direction/workspace/cycling), click/touch/focus-follows-mouse shows ~0.9 s then fades. Hold Mod to show until release then fade. Same-window refocus does nothing; new focus resets 0.9 s without flicker. Hidden on single-window focused workspace.
- Visual only: no geometry/layout/input region/hit-test change. Focus motion fade, instant if disabled. No timer/wake/frame when settled without pending deadline.

# Window states
- Minimize removes from layout, saves slot/geometry. Restore via dock, Alt+Tab or valid activation; advance focus if focused.
- Publish minimized/maximized/fullscreen for native/X11. Silent X11 activation cannot steal unrelated focus.

# Toplevel icons
- xdg_toplevel_icon_manager_v1: advertise 32/64; copy ≤8 square SHM images (1–512 px), immutable after assignment. Null clears; release with toplevel. Panel gets metadata/pixels.

# XWayland
- --xwayland lazy|on|off (lazy default): rootless server. Reserve display, restart on next connection after exit, clean sockets/authority. Nix server independent of PATH.
- Native/X11 share layout/focus/state/workspaces. Respect transient geometry, override-redirect placement, frame extents (_GTK_FRAME_EXTENTS then _NET_FRAME_EXTENTS).
- Bridge UTF-8 clipboard ≤240 KiB; native advertised MIME types. Separate primary selection. Respect focus, owner lifetime, drag serial/action.
- Data-control selections follow protocol, independent of screen-sharing policy. --xwayland-keys rules|none|all (rules default): unfocused key forwarding. Unless none, middle/extra buttons (BTN_MIDDLE..BTN_TASK, never left/right) over native windows also sent to Xwayland as XInput2 raw events (e.g. Discord recorder). Button only, no position/motion or core click to X window. Never locked/greeter.

# Small protocols
- wl_compositor v6, wl_subcompositor v1, wl_shm v1, wl_seat v5, wl_data_device_manager v3, xdg_wm_base v3, wl_output v4, zxdg_output_manager_v1 v3, zwlr_layer_shell_v1 v4.
- Input regions, popup grabs, data drags, xdg_toplevel_drag_v1: committed state, input serials/grabs/lifetime. Empty region passes through; null restores default.
- Privileged/test globals eligible peers only: headless virtual pointer/fake DRM lease; XWayland shell only its server. Security-context listener lifetime/isolation.
- Server decorations. Single-pixel buffers/alpha modifiers/content type apply on commit; modal children block parent tree. Export/import handles unguessable/lifetime-bound. Toplevel tags re-resolve rules.
- System bell configured command/optional flash, ≤1 per 100 ms.
