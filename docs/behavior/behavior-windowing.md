# Activation
- `xdg_activation_v1` tokens are unguessable, single-use, focus/serial validated and expire after 10 s. Valid activation focuses and switches workspace; invalid activation marks urgency without stealing focus. Clear urgency on focus/unmap.
- Compositor launches receive `XDG_ACTIVATION_TOKEN` except silent starts.

# Floating
- Floating windows retain position/size above tiles; focus raises. `Mod+T` toggles; `Mod+Left` moves and `Mod+Right` resizes, floating first. Client move/resize and X11 equivalents behave alike.
- Dialogs, fixed-size windows and configured apps float automatically. Center dialogs on parents. First float uses preferred size; restore prior geometry or tile slot on later transitions.
- Preserve pointer offset across workspace moves. During drag, `tile-drag-key` (Shift default) toggles placement preview; Escape cancels preview; release places at the shown slot or stays floating. Manual drops can reserve columns.
- Honor size limits and keep 32 px visible. Directional focus uses geometry; directional move shifts floating windows 5% of output. Drag never waits for a new client buffer; throttle resize to one outstanding configure. Borders follow committed geometry.

# Window states
- Minimized windows leave layout and save their slot/geometry. Restore via dock, Alt+Tab or valid activation; advance focus when minimizing focused window.
- Native and X11 state requests share behavior; publish corresponding minimized/maximized/fullscreen state. Silent X11 app activation cannot steal focus from unrelated apps.

# Toplevel icons
- `xdg_toplevel_icon_manager_v1` advertises 32/64 sizes; copies up to eight square SHM images (1–512 px), immutable after assignment. Null clears; release with toplevel. Panel receives metadata and pixels.

# XWayland
- `--xwayland lazy|on|off` (default lazy) controls rootless server. Reserve display, restart on next connection after exit and clean up session sockets/authority. Nix package supplies server independently of PATH.
- Native and X11 windows share layout, focus, state and workspace semantics. Respect transient geometry, override-redirect placement and frame extents (`_GTK_FRAME_EXTENTS`, then `_NET_FRAME_EXTENTS`).
- Bridge UTF-8 text clipboard up to 240 KiB; native clipboard supports advertised MIME types. Keep primary selection separate. Respect focus, owner lifetime and drag serial/action negotiation.
- Data-control protocols expose selections according to their contract, independent of screen-sharing policy. `--xwayland-keys rules|none|all` controls unfocused key forwarding (default rules).

# Small protocols
- Core: `wl_compositor` v6, `wl_subcompositor` v1, `wl_shm` v1, `wl_seat` v5, `wl_data_device_manager` v3, `xdg_wm_base` v3, `wl_output` v4, `zxdg_output_manager_v1` v3, `zwlr_layer_shell_v1` v4.
- Input regions, popup grabs, data drags and `xdg_toplevel_drag_v1` apply committed state and respect input serials, grabs and lifetime. Empty input region passes through; null restores default.
- Scope privileged/test globals to eligible peers: headless virtual pointer and fake DRM lease; XWayland shell only for its server. Honor security-context listener lifetime and isolation.
- Decorations are server-side. Single-pixel buffers, alpha modifiers and content type hints apply on commit; modal children block their parent tree. Export/import handles are unguessable and lifetime-bound. Toplevel tags re-resolve matching rules.
- System bell uses configured command and optional flash, rate-limited to one per 100 ms.
