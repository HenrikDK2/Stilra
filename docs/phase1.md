# Phase 1 spec

Minimal tiling Wayland compositor. Deferred: panels, widgets, themes, animations, GPU composition, KMS backend.

## Behavior

- Tiling per workspace using the workspace's current layout (see Config).
- New window: focused, takes slot 1. Close: focus the next.
- Border 2 px: distinct color when focused, dim otherwise.
- Focus: prefer perpendicular overlap and nearest facing edge in the arrow's direction; otherwise nearest center. No wraparound.
- Move: swap with that neighbor, focus follows the window.
- Fullscreen: Mod+F and xdg_toplevel fullscreen requests share per-window state. Fullscreen covers the single output without borders and configures the client with the output size and `fullscreen` state. Leaving fullscreen restores tiled or floating geometry. Directional focus and swap do nothing while fullscreen.
- Ten workspaces, one visible. Keys 1-9 -> 1-9, key 0 -> 10. Send does not follow.
- Launcher is external and needs `zwlr_layer_shell_v1` (keyboard-interactive overlay), which wm implements. A positive exclusive zone reserves its size plus the margin on its anchored edge.

## Config

File: `--config <file>`, else `$XDG_CONFIG_HOME/wm/config`, else built-in defaults (`wm --default-config` prints them, fully commented).

```
terminal = foot
launcher = wofi --show drun

gaps {
    inner = 8     # px between windows
    outer = 12    # px between windows and the screen edge
}

layout centered {
    columns = 25% 50% 25%
    fill    = middle, left, right   # where windows 1, 2, 3 go
    extra   = right                 # where further windows stack
    empty   = keep                  # keep | collapse
}

keybinds {
    Super+Return = terminal
    Super+Left   = focus left
    Super+1      = workspace 1
    Super+D      = none             # remove a default binding
}

app discord {
    global-keys    = F13, Ctrl+Shift+M
    exclusive-keys = F14
    start          = discord --start-minimized   # run at wm start, with flags
    delay          = 5s
    workspace      = 3
    silent         = yes            # stay on the current workspace
}
```

Syntax: `name = value` settings; `name [label] { ... }` blocks; `#` comments to end of line; one setting per line; values are comma-separated lists where noted. Unknown names are errors.

Top level:
- `panel { }`, `theme { }`: see Panel. Unknown panel and theme keys warn.
- `terminal`, `launcher`: command lines with flags, quoted like `start`. CLI beats environment beats config beats built-in.
- `output { }`: `reference-white` in whole nits, 80–1000 (default 203). See HDR.
- `gaps { }`: `inner` and `outer` in px, default 0. `inner` separates neighboring tiled windows (and kept-empty columns); `outer` insets the tiled area from every screen edge. Fullscreen ignores gaps; floating windows are unaffected. A `layout` block may hold its own `gaps { }`, overriding these for that layout.
- `layout <name> { }`: any number; the first is the default. Defining any layout replaces the built-ins (`master-stack`, `centered`).
- `keybinds { }`: one block; entries override the default table below.
- `app <app-id> { }`: one per application; `*` allowed at either end of the id; case-sensitive. X11 windows match by class.

`layout`:
- `columns`: widths left to right, as percentages or bare weights; normalized to the output width.
- `fill`: column for window 1, 2, ...; default left to right. Names: `left`, `right` (2 columns), plus `middle` (3 columns); any count: `1st`, `2nd`, `3rd`, `4th`... or `1`, `2`.... A column may repeat or be absent (absent and not `extra`: a spacer).
- `extra`: column that stacks all further windows; default the last in `fill`.
- `empty`: `collapse` (default) shares empty columns' width among the others; `keep` leaves them blank.
- Windows in a column stack vertically, equally split. Each workspace remembers its layout.

`keybinds`:
- `<combo> = <action>`. Actions: `terminal`, `launcher`, `focus|move left|right|up|down`, `fullscreen`, `float`, `layout next|prev`, `workspace|send 1..10`, `close`, `exit`, `none`.
- Combo: modifiers `Mod`, `Super`, `Alt`, `Ctrl`, `Shift` joined by `+`, then a US key name or `code<N>` (evdev). `Mod` follows `--mod`.

`app`:
- `global-keys`: combos the app receives without focus, on any workspace; the focused client still receives them; a wm binding on the same combo wins.
- `exclusive-keys`: as above, but hidden from the focused client and winning over wm bindings.
- `floating = yes`: the app's windows start floating. Default `no` leaves dialog and fixed-size rules active.
- `opacity`, `blur`, `frost`: see Translucency.
- `start = <command> [flags...]`: run the command with its flags when wm starts, e.g. `start = discord --start-minimized --profile "My Profile"`. Words split on spaces; double quotes keep spaces; `\"` and `\\` escape. No shell. Absent: not started. Starts with equal deadlines run in config order. Reload schedules new app/command pairs once, cancels removed pending starts and leaves running children alone.
- `delay = <duration>` (`500ms`, `5s`, `2m`): wait that long after wm is ready before `start`. Newly added starts count from the valid reload. Default: none.
- `workspace = 1..10`: the app's windows open on that workspace. Reloaded rules apply at the next map. Default: the workspace current at map time.
- `silent = yes`: do not switch to that workspace when the window opens. Keep existing focus. Default `no`: wm switches to the destination and focuses the window at map time.
- Press and release reach each matching client's keyboards once; releases follow the press recipients through focus and modifier changes; unmap releases held keys.
- Deliberate protocol stretch: unfocused keyboards receive modifiers and key without enter or leave. Without an `app` rule, only the focused client receives keys.

Tooling:
- Errors: `file:line:column`, the source line with the word underlined, what was expected, and the nearest valid name when one is close. All errors in the file are reported, not only the first.
- `wm --check-config [file]`: validate and exit 0/1; starts nothing.
- Reload on save (inotify, no polling): a valid save applies at once. Workspaces keep their layout by name; a removed layout falls back to the first.
- Invalid file at startup: wm starts with built-ins. Only `--check-config` exits with a validation failure.
- Invalid file on save: the running config stays; wm shows an on-screen banner (in-house bitmap font) and prints the same text to stderr. The banner lists each error in plain words: line number, the offending line with the word marked, what is wrong, and the fix or nearest valid name. It shows up to eight errors and a remaining count. Every save updates it; a valid file clears it.
- Banner: centered at the top, at most 70% of output width. Glyph scale 2 through 2560 px, 3 above. Headline gives the count; wrapped error groups have one blank line between them. Source is dimmed; the offending word uses the accent color.
- Missing launcher or terminal on shortcut: show the program name, setting and config path for three seconds, then restore any config errors.
- Wording: say what the user should type, not parser terms (`'colums' is not a setting here. Did you mean 'columns'?`, not `unexpected identifier`).

## Keybindings

`Mod` = Super; `--mod alt` makes it Alt. The table lists defaults overridden by `keybinds`; use `none` to remove one. Matching uses evdev keycodes and tracked modifiers.

| Keys | Action |
| --- | --- |
| Mod+Return | terminal (`foot`; `--terminal`, `WM_TERMINAL`) |
| Mod+Space | launcher (`lookapp`; `--launcher`, `WM_LAUNCHER`, e.g. `wofi --show drun`) |
| Mod+Arrow | focus in direction |
| Mod+Shift+Arrow | move window in direction |
| Mod+F | toggle fullscreen |
| Mod+N, Mod+S | open panel from clock, status |
| Mod+T | toggle floating |
| Mod+Left button drag | float and move window |
| Mod+Right button drag | float and resize window |
| Mod+Tab, Mod+Shift+Tab | next, previous layout on the current workspace |
| Mod+1..9, Mod+0 | switch to workspace 1..9, 10 |
| Mod+Shift+1..9, Mod+Shift+0 | send window to workspace 1..9, 10 |
| Mod+D, Alt+F4 | close focused window |
| Mod+Shift+E | exit wm |

## XWayland

- `--xwayland lazy` (default) reserves a display and starts rootless Xwayland on the first connection. `on` starts it at startup. `off` disables the display. Children inherit `DISPLAY` and `XAUTHORITY` when enabled.
- wm retains the display listeners after Xwayland exits. The next connection starts a fresh server. Session shutdown removes the sockets, lock and authority file.
- X11 toplevels share layout, borders, focus, close, fullscreen, workspaces and trace events with native windows. Transient, dialog and utility windows use their requested size. Override-redirect windows use X root coordinates.
- Text clipboard transfers support `UTF8_STRING` and Wayland `text/plain` with optional UTF-8 charset, up to 240 KiB.
- `--xwayland-keys rules` (default) matches the class component of `WM_CLASS` against pass rules. Matching unfocused windows receive targeted core X key events. `none` disables unfocused delivery. `all` sends every unfocused press and release through Xwayland's seat, including compositor shortcuts.

## Floating

- A window is tiled or floating, per window. Floating windows keep their own position and size, stack above tiled ones, and stay on their workspace. Focus or click raises.
- `Mod+T`: toggle floating on the focused window.
- `Mod+Left button` drag on any window: it becomes floating if tiled and follows the pointer.
- `Mod+Right button` drag: resize from the corner nearest the pointer; a tiled window becomes floating first.
- Client title bars (client-side decorations): `xdg_toplevel.move` and `.resize` requests do the same as the Mod drags, so dragging a title bar floats and moves the window. `set_maximized` returns it to tiling; `unset_maximized` floats it. Minimize is ignored. X11 `_NET_WM_MOVERESIZE` maps the same way.
- Size on first float: the client's preferred size (configure 0x0), centered under the pointer for a drag, on the output for `Mod+T`. Later floats restore the last floating geometry.
- Back to tiling: the window returns to its previous slot if it still exists, else the last slot.
- Floating automatically: windows with a parent (dialogs), windows whose min and max size are equal, and apps with `floating = yes` in their `app` block. Dialogs center on their parent.
- Limits: client min/max size respected; at least 32 px of the window stays on the output.
- `Mod+Arrow` picks floating and tiled windows alike by geometry. For overlapping windows, use center direction; ties prefer the nearer center. `Mod+Shift+Arrow` on a floating window moves it by 5 % of the output. Fullscreen works on floating windows.
- Drags never wait for the client: the window moves with the last committed buffer; resize configures are throttled to one in flight.
- Trace: `float <window id>:<0|1>`.

## Translucency, blur, frost

```
window {
    opacity = 90%     # multiplier on client alpha
    blur    = 12      # px blur radius of whatever is behind translucent pixels; 0 = off
    frost   = 15%     # frosted glass: tint plus fine noise over the blur; 0% = plain blur
}

app foot {
    opacity = 80%
    blur    = 20
    frost   = 0%
}
```

- `window { }` sets defaults for every window; the same three settings in an `app` block override them. Defaults: `opacity = 100%`, `blur = 0`, `frost = 0%`.
- Percentages are whole numbers from 0 to 100. Blur radius is 0–65535 output pixels, with target Gaussian σ = radius/2. Later matching app rules win per setting. Subsurfaces and popups inherit their window’s effects.
- Blur samples the lower scene across tile boundaries and clamps at output edges. Frost then mixes the blur toward neutral gray 192/255. At 20% frost, tint is 20% and fixed noise is at most ±2/255. Radius 0 uses the unblurred backdrop.
- For opacity `o`, premultiplied client color `C`, client alpha `a` and frosted backdrop `B`, output RGB is `o·C + (1 − o·a)·B`. Opaque client pixels give `o·C + (1 − o)·B`.
- Translucent pixels come from `opacity` below 100 % or from the client's own alpha (ARGB buffers). Blur and frost apply behind exactly those pixels; opaque pixels cost nothing extra.
- Behind a window: wallpaper, lower layers and any windows beneath it (tiled under floating).
- Fullscreen windows are always opaque, unblurred. Transparent client pixels composite over black.
- Borders stay opaque. Focus recolors only visible borders. Blur samples the neutral border underneath the focus highlight.
- Cost rules: blurred backdrop is cached per window and recomputed only where the content behind it changes; a static desktop composes with zero blur work. Frame budget at 5120x1440@120 holds while a blurred window moves or its backdrop animates; if it cannot in software, blur quality drops (smaller internal resolution) before frames are missed.

Separate process `wallpaper` on the `zwlr_layer_shell_v1` background layer; works on any layer-shell compositor.

```
wallpaper {
    path       = ~/Pictures/wallpapers   # one image, or a folder searched recursively
    mode       = fill                    # fill | fit | stretch | center | tile | solid
    color      = #1e1e2e                 # behind fit/center, or the whole screen for solid
    interval   = 10m                     # slideshow period; absent = static
    order      = random                  # random | sorted
    transition = fade                    # none | fade | slide | wipe
    duration   = 600ms
}
```

- CLI mirrors swaybg: `wallpaper -i <path> -m <mode> -c <color> [-o <output>] [--interval T] [--order O] [--transition T] [--duration T]`.
- Output selectors scope following options. Matching selectors and `*` apply in command-line order.
- Fill center-crops; fit and center use the background color for uncovered pixels. Transparent pixels composite over that color.
- Decode PNG, 8-bit Huffman JPEG, PPM and PGM in-house; limit 64 Mi pixels. Reduce 16-bit PNG samples to their high byte.
- Sorted directories use pathname order; random selection avoids immediate repeats. Skip unreadable images; use color when none remain.
- Slideshow interval starts after presentation of each completed image. Slide pushes left; wipe reveals from the left.
- wm starts the sibling `wallpaper` executable or searches PATH. A changed block restarts it, removal stops it, and an unchanged block preserves it. A failed child gets one retry, then stderr and an on-screen notice.
- Idle: zero wakeups between slideshow changes; no redraw outside transitions.

## Panel

Separate process `panel` (`crates/panel/app`), a left-docked rail and drawer on the `zwlr_layer_shell_v1` top layer. Layout, sizes, states and interactions: `design/panel/README.md`; reference renders `design/panel/dark.png`, `expanded.png`. Default theme is the dark palette.

```
panel {
    theme     = dark            # base palette: dark | light; tokens below override it
    font      = Noto Sans       # family name or path to .ttf/.otf
    mono      = Noto Sans Mono
    clock     = 24h             # 24h | 12h
    week      = iso             # iso | none: week numbers in the calendar
    dock      = foot firefox nautilus   # pinned app IDs, in order
}

theme {                         # every color in the panel; #rrggbb or #rrggbbaa
    accent         = #f5a524
    accent-ink     = #1c1200    # text/icons on accent fill
    accent-text    = #f7b54a
    accent-soft    = #f5a52429
    text-1         = #eceef2
    text-2         = #b6bcc8
    text-3         = #8e95a3
    glass          = #14161cc7
    popover        = #14161ceb
    card           = #ffffff0e
    hover          = #ffffff17
    separator      = #ffffff17
    border         = #ffffff1f  # 1 px hairline
    highlight      = #ffffff14  # 1 px inner top highlight
    shadow         = #00000073
    focus          = #f7b54a
    ws-empty       = #ffffff09
    ws-occupied    = #ffffff1c
    ws-active      = #f5a524
    toggle-off     = #ffffff0e
    slider-track   = #ffffff24
    badge          = #f5a524
    danger         = #ff6b5e    # low battery, errors
    success        = #4cc38a
}
```

- Panel reads the `panel` and `theme` blocks from the wm config file (same path rules and syntax as `## Config`). Unknown keys or bad colors: warning on stderr, default kept. `theme = light` switches base tokens to the light column of the design README; set tokens override either base.
- Config change (file rename/write completion): panel re-reads and redraws without restarting. wm starts the sibling `panel` executable like `wallpaper` when a `panel` block exists, passing `--config <path>`. Removing the block stops the child. Editing either block keeps its PID.
- Surfaces: rail reserves 80 px (margin 8 + `exclusive_zone` 72; wm adds the anchored-edge margin to the zone like sway and Hyprland), LEFT|TOP|BOTTOM anchor. Drawer opens by resizing the same layer surface (no reflow). Popovers and workspace preview are `xdg_popup` children. Blur behind glass via `ext_background_effect_manager_v1` blur region when advertised, else plain glass.
- Data: workspaces from `ext_workspace_manager_v1`; windows, focus and activation from `zwlr_foreign_toplevel_manager_v1`; read-only title, app ID and stable per-map identifier from `ext_foreign_toplevel_list_v1`. Both list native and managed XWayland windows. Minimize requests are ignored (wm has no minimized state); per-workspace layout sketch and tiling mode (plus mode toggle) from `wm_panel_v1` (wm private protocol, `crates/wm/compositor/protocols/`). Clock, calendar from `/etc/localtime` (TZif, in-house). Network (NetworkManager), Bluetooth (BlueZ), battery (UPower), brightness (logind + sysfs backlight), media (MPRIS), notifications (panel owns `org.freedesktop.Notifications`) over in-house D-Bus (`crates/shared/dbus`). Volume via PipeWire. Missing service: its control shows unavailable; panel keeps running.
- Rendering: in-house anti-aliased vector rasterizer and icon set (`crates/shared/raster`), in-house TrueType/OpenType text with variable-weight support (`crates/shared/font`). Premultiplied ARGB8888 `wl_shm` buffers, damage per changed widget.
- Idle: zero wakeups except the minute tick (clock) and service events. Redraw only damaged widgets. No polling of sysfs or services.
- Keyboard: Super+N opens drawer from clock, Super+S from status group (wm keybind actions `panel clock` and `panel status`, delivered over `wm_panel_v1`); arrows move focus, Enter/Space toggles, Esc closes innermost surface.

## Backends

- `--backend headless [--size WxH]`: renders to memory; input via `zwp_virtual_keyboard_v1`. Used by agents, tests, benchmarks.
- `--renderer software|vulkan|auto` defaults to software. Explicit Vulkan renders headless SDR quads and falls back per frame for direct frames, blur, frost, HDR and diagnostic overlays. Dumps transfer through staging. `WM_VK_RENDER_NODE` selects a render-node path or `0` for lavapipe. Automatic selection follows ADR 0003.
- Headless reads `WM_TEST_TIME_SCALE` once at startup (positive integer divisor, default 1). Scales shortcut notices, shutdown deadline, stall watchdog and autostart delays. Frame pacing uses real time.
- `--backend kms`: single text-VT output, atomic flips and physical seat; [options and acceptance](hardware-test.md).
- KMS HDR scanout (hardware unverified): `--dry-run --hdr on` reports PQ/BT.2020 XR30 properties, previous values and SDR fallback reasons. Live scanout converts directly into XR30 buffers, supports VRR, and retries in SDR if the HDR modeset fails. VT release and exit restore the saved connector values.
- `--backend nested`: window on a host compositor via `wayland-client` + `wl_shm`; input from the host seat.

## HDR

Headless `--hdr on` advertises BT.2020 PQ with configured peak, minimum and reference white (defaults 1000, 0.005 and 203 nits). It converts damaged SDR spans to 10-bit PQ. Unobscured opaque color-managed surfaces convert directly to output space, with EETF tone mapping for content above output peak. Matching fullscreen 10-bit images copy unchanged. Translucent HDR images blend over the output in linear light. Overlapping higher SDR layers, blur and opacity effects use an 8-bit tone-mapped SDR image in normal stacking order. With `--hdr off`, all HDR surfaces use this SDR path. A reference-white change converts the full frame. Frame dumps use binary PPM with maxval 1023 and two big-endian bytes per RGB sample. Default `--hdr off` dumps 8-bit RGB.

## Calibration

`wm-calibrate` shows paper white (80–400 nits), peak clipping, then near-black steps. Left/Right adjust. Return advances and saves at the last step. Escape discards. On a surface with preferred BT.2020 PQ encoding, the client tags the patterns and encodes absolute luminance with PQ. SDR patterns show “preview, needs HDR output”.

Save updates `reference-white`, `peak` and `min` in the config’s `output` block. Use `--config FILE` to select a config or `--dry-run` to print the block.

## Performance rules

- One thread, one epoll loop (pixel worker pool: `docs/decisions/0002-pixel-worker-threads.md`). Zero idle wakeups. Compose damage immediately. Pace visible frame callbacks with a one-shot headless timer on a fixed monotonic refresh grid (`--refresh Hz`, default 120), or a host frame callback when nested.
- Compose only on damage, only the damaged region. For an exposed opaque SDR top surface with effects off, keep visible committed pixels in the output frame and clipped pixels in the shadow. Restore the shadow before another paint needs those pixels.
- Present an opaque output-sized client buffer directly when geometry, overlays, effects and output color permit. Headless reads the mapping, nested shares host-mappable shrink-sealed shm, and KMS copies damage into scanout.
- Hold direct buffers through frame replacement and host release. Restore committed pixels and repaint the full output when composition resumes.
- Key and commit paths: no blocking I/O, allocation or logging after startup. Generated Wayland events may allocate owned protocol arrays. Resizing a committed image may allocate its shadow. Spawn may block only for `fork`/`exec`.
- Tracing: preallocated buffer, one branch when disabled.

## Linux DMA-BUF

`zwp_linux_dmabuf_v1` v4 default and surface feedback advertise LINEAR XR24, AR24, XR30 and AR30. The main and tranche device use the render node device number, or zero without a render node. Each client may hold 256 imported plane descriptors.
The software renderer waits for the writer’s sync_file on epoll and brackets mapped udmabuf reads with DMA_BUF_IOCTL_SYNC. Other exporters open the Vulkan copier on first use. Feedback then includes supported transfer-source modifiers in the render tranche. GPU copies transfer the full image and update damaged software pixels. An unchanged, undamaged reattach reuses the retained image. Copies wait on epoll and apply in surface commit order. Failed copies render opaque black and trace `dmabuf-copy-failed <surface>`. Release follows presentation of the replacing frame.

## Color management

`wp_color_manager_v1` version 1 accepts named parametric descriptions with perceptual intent. Surface commits apply color state, including synchronized subsurface commits. Unset and XWayland surfaces use SDR sRGB. Preferred descriptions follow the output, initially SDR sRGB.

`wp_color_representation_manager_v1` tracks alpha, coefficients, range, and chroma location on surface commits, including synchronized subsurfaces.
Defaults are premultiplied-electrical, identity, full range, and unset chroma location. YCbCr buffers and rendering support follow with dmabuf.

## Presentation feedback

`wp_presentation` reports CLOCK_MONOTONIC time on the same readiness signal as frame callbacks. Headless software uses the frame tick and refresh period. Vulkan reports submitted feedback on render fence completion and paces completed callbacks on the refresh grid. Nested uses host frame completion with unknown refresh. KMS uses the DRM timestamp and vblank sequence, with zero refresh under VRR. Headless and nested set ZERO_COPY on feedback for the surface supplying the direct frame. KMS sets VSYNC, and page flips also set HW_CLOCK and HW_COMPLETION. Replaced unsubmitted commits, hidden surfaces, and destroyed surfaces discard outstanding commit feedback. Disconnect drops the surface and its feedback.

## Trace contract

`wm --trace <file>` buffers events and writes them on exit: `<CLOCK_MONOTONIC ns> <event> <arg>` per line.

| Event | Arg | When |
| --- | --- | --- |
| `dmabuf` | `surface=<id> fmt=<fourcc> mod=<hex> exporter=<name> path=cpu\|gpu-needed` | surface imports a DMA-BUF |
| `color-repr` | `surface=<id> alpha=<m> coeffs=<c> range=<r>` | commit changes effective color representation |
| `color` | `surface=<id> primaries=<p> tf=<tf> max=<nits>` | commit changes effective color description |
| `key_in` | `<evdev keycode>:<0\|1>` | key read from backend |
| `config` | `ok` or `error` | saved configuration applied or rejected |
| `pass` | window id | key forwarded to an unfocused keyboard |
| `action` | action name | dispatch finished (spawn: `exec` requested) |
| `spawn` | child pid | child created |
| `autostart` | child pid | configured start command spawned |
| `x_map_request` | XID | WM received X11 MapRequest |
| `map` | window id | first buffer commit of a new toplevel |
| `focus` | surface id, or 0 for no focus | keyboard focus changed |
| `float` | window id:0 or 1 | returned to tiling or became floating |
| `blur` | surface id | backdrop recomputed for the surface |
| `blur-tiles` | count | output-aligned 128 × 128 tiles built for that paint |
| `blur-quality` | cache row spacing | costly damage enables compact blur rows |
| `compose-ns`, `compose-idle-ns` | ns | measured headless composition with damage or idle, respectively (`WM_BENCH_COMPOSE=1`) |
| `blur-ns`, `blur-bytes` | ns, bytes | tile construction time and retained tile storage on measured rebuilds |
| `frame` | frame seq | composed frame handed to backend |
| `callback-tick` | scheduled CLOCK_MONOTONIC ns | headless callback timer consumed |
| `present` | frame seq | host presentation/frame done or KMS flip completion |
| `presentation-presented` | surface id | a feedback object reports presentation |
| `presentation-discarded` | surface id | a feedback object reports discard |

KMS records `present_kernel_ns` immediately after `present`, with the DRM event timestamp in monotonic nanoseconds.

`wm-bench` injects via virtual keyboard and stamps sends with `wm_sys::time::monotonic_ns()`.

| Metric | Span |
| --- | --- |
| Shortcut dispatch | `key_in` -> `action` |
| Focus, key to visible | send -> first `frame` after `focus` |
| Launch, key to first frame | send -> first `frame` after `map` |
| Launch: dispatch | `key_in` -> `spawn` |
| Launch: terminal startup | `spawn` -> `map` |
| Launch: composition | `map` -> `frame` |

Software timing proxies: exclude keyboard hardware, kernel input, scanout, panel response. Reports must say so.
