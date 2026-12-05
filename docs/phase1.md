# Phase 1 spec

Minimal tiling Wayland compositor. Deferred: panels, widgets, themes, GPU composition, KMS backend.

## Behavior

- Tiling per workspace using the workspace's current layout (see Config).
- New window: focused, takes slot 1. Close: focus the next.
- Border 2 logical px (`round(2 * scale)` physical, at least 1): `outline-active` when focused, `outline-inactive` otherwise (see Animations). It surrounds the window geometry: `xdg_surface.set_window_geometry` (applied on commit, size > 0 else `invalid_size`, clamped to the buffer) marks the window inside the buffer, so CSD shadows lie outside the border and are never drawn. Layout, focus outline, hit testing (pointer enters only inside the border), animations, snapshots and popup placement use the geometry; surface-local pointer and subsurface coordinates still count from the buffer corner. Without a geometry the whole buffer is the window.
- Layout never waits for the client: a new window maps on its first buffer (configured for its predicted slot); a retiled window shows its last buffer in its new tile at once, cropped, and until it commits after acking the new size, its edge pixels repeat to fill the tile (never a blank area).
- Focus: prefer perpendicular overlap and nearest facing edge in the arrow's direction; otherwise nearest center. No wraparound.
- Pointer focus (`focus-follows-mouse = yes`, default; `no` = click only; applies on reload): real pointer motion focuses the window under the pointer (topmost wins, XWayland same). Windows moving under a still pointer (retile, animation, workspace switch, close) never move focus. No focus change while a button is held, during Mod drag/resize, under a popup grab, or while an exclusive-keyboard layer surface (launcher, lock) is mapped. Layer surfaces, popups and X11 override-redirect windows never take focus by hover. No pointer warp. A click focuses the window under it in both modes.
- Move: swap with that neighbor, focus follows the window.
- Fullscreen: Mod+F and xdg_toplevel fullscreen requests share per-window state. Fullscreen covers the single output without borders and configures the client with the output size and `fullscreen` state. Leaving fullscreen restores tiled or floating geometry. Directional focus and swap do nothing while fullscreen.
- Ten workspaces, one visible. Keys 1-9 -> 1-9, key 0 -> 10. Send does not follow.
- Launcher is external and needs `zwlr_layer_shell_v1` (keyboard-interactive overlay), which wm implements. A positive exclusive zone reserves its size plus the margin on its anchored edge.

## Config

wm reads `--config <file>`, else `$XDG_CONFIG_HOME/stilra/config` (default `~/.config/stilra/config`). On startup it creates missing parent directories, atomically installs its embedded default text if the default file is absent, then loads the file. An existing file stays intact. If installation fails, wm prints one stderr line and parses the embedded text in memory. An explicit missing file is an error.

`wm --default-config` prints the compositor's default file. The parser takes defaults from that text and applies user settings over them. Comments describe each setting. Where shown, `@default` keeps an optional value unset or follows the backend or base palette. Named rules need a name or match before they apply.

When the user path has no entry, `STILRA_DEFAULT_CONFIG` can name an existing system default. Restart the session to pick up a newly added user file when wm started with the system default.

Panel, wallpaper and the portal install their own missing blocks in writable files when they start. Read-only files use component defaults for missing blocks. All components share the `theme` color tokens. Appending a block preserves existing text and uses an atomic replacement. A standalone component can start a file at the default path with its own block. The portal reads its initial settings from `screenshare` and receives live changes from wm. Calibrate saves to the compositor's `output` block.

```
terminal = foot
launcher = wofi --show drun
allow-tearing = on    # honor fullscreen presentation hints (on by default)
focus-follows-mouse = yes    # yes | no; see Behavior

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

Syntax: `name = value` settings; `name [label] { ... }` blocks; `#` comments to end of line outside quoted text and color literals; one setting per line. Unknown names are errors except where noted.

Top level:
- `panel = on|off|@default`, `panel { }`: see Panel. Unknown panel keys warn.
- `theme { }`: shared color overrides in `#rrggbb` or `#rrggbbaa` form. Omitted tokens keep their built-in defaults. See the table in Panel. Unknown tokens warn.
- `wallpaper = on|off`, `wallpaper { }`, `window { }`: see Translucency, blur, frost and Floating.
- `allow-tearing = on|off`: see Tearing control. `focus-follows-mouse = yes|no`: see Behavior.
- `workspace-swipe`, `keyboard-layouts`, `keyboard-keymap`, `input NAME { }`, `gestures { }`: see Input devices.
- `files { }`: see Files. wm accepts the block and skips its body, nested blocks included, without diagnostics.
- `terminal`, `launcher`: command lines with flags, quoted like `start`. CLI beats environment beats config beats built-in.
- `bell`: command line started when a client rings `xdg_system_bell_v1` (quoted like `terminal`); none by default, a missing program means no bell. See Small protocols.
- `bell-flash`: `on` flashes the output on a system bell. Default `off`. See Small protocols.
- `nested-host-key = <key>`: key that releases input capture when nested (default `Right Ctrl`); key names as in `keybinds` plus `left-|right-ctrl|shift|alt|super`, `menu`, `scroll-lock`, `pause`; spaces count as `-`. See Backends.
- `output { }`: `reference-white` in whole nits, 80–1000 (default 203), `vividness`, `brightness`, `night-*`, `icc`, see HDR; `scale`, `xwayland-scale = native | upscale` (default `native`), see Scale. `output NAME { enabled = yes|no }`: one output, see Outputs.
- `gaps { }`: `inner` and `outer` in px, default 0. `inner` separates neighboring tiled windows (and kept-empty columns); `outer` insets the tiled area from every screen edge. Fullscreen ignores gaps; floating windows are unaffected. A `layout` block may hold its own `gaps { }`, overriding these for that layout.
- `layout <name> { }`: any number; the first is the default. Defining any layout replaces the built-ins (`master-stack`, `centered`).
- `keybinds { }`: one block; entries override the default table below.
- `app <app-id> { }`: one per application; `*` allowed at either end of the id; case-sensitive. X11 windows match by class. `app tag:<name> { }` matches toplevels by their `xdg_toplevel_tag_v1` tag instead of the app id (same `*` rules) for floating, workspace, silent, effects and border colors; keyboard `pass` rules and `start` use app ids only.
- `screenshare { }`: one block; see `screenshare` below and Screen sharing.
- `animations { }`, `animations = on|off`: see Animations.
- `idle { }`: one block; see Idle and power.

`layout`:
- `columns`: widths left to right, as percentages or bare weights; normalized to the output width.
- `fill`: column for window 1, 2, ...; default left to right. Names: `left`, `right` (2 columns), plus `middle` (3 columns); any count: `1st`, `2nd`, `3rd`, `4th`... or `1`, `2`.... A column may repeat or be absent (absent and not `extra`: a spacer).
- `extra`: column that stacks all further windows; default the last in `fill`.
- `empty`: `collapse` (default) shares empty columns' width among the others; `keep` leaves them blank.
- Windows in a column stack vertically, equally split. Each workspace remembers its layout.

`keybinds`:
- `<combo> = <action>`. Actions: `terminal`, `launcher`, `spawn <command>`, `focus|move left|right|up|down`, `fullscreen`, `float`, `layout next|prev`, `keyboard-layout next`, `panel clock|status`, `workspace|send 1..10`, `close`, `exit`, `share switch|private|stop`, `screenshot`, `none`.
- `spawn <command>`: runs the rest of the line as a command with flags, quoted like `start`; no shell. The program is looked up in `PATH` at config load; missing: notice as for `terminal`. Each press starts a new process.
- Combo: modifiers `Mod`, `Super`, `Alt`, `Ctrl`, `Shift` joined by `+`, then a US key name (including `Print`, `volume-up`, `volume-down`, `mute`, `mic-mute`, `brightness-up`, `brightness-down` or their XF86 names) or `code<N>` (evdev). `Mod` follows `--mod`.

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
- `share-direct = ask|allow|deny`: overrides `screenshare.direct` for direct capture clients. For this key the label matches the client's executable basename (`/proc/<pid>/exe`, e.g. `app obs`), not its app id. Precedence: `share-direct`, then a saved `always` answer, then `screenshare.direct`.
- `share-dmabuf = yes`: portal sessions of this frontend app id are also offered DmaBuf (udmabuf) buffers. Default `no`: MemFd only.

`screenshare` (see Screen sharing):
```
screenshare {
    direct             = ask    # ask | allow | deny
    max-fps            = auto   # auto | 15..240
    resize             = fit    # fit | resize
    stream-size        = auto   # auto | native | half | 1080p
    border             = yes
    hide-notifications = yes
    remember           = ask    # ask | never
    keepalive          = off    # off | <duration>
    exclude password-managers { }
    exclude notifications { }
    exclude {
        app-id = org.keepassxc.*
        mode   = blur
    }
    exclude {
        title = *Private Browsing*
    }
}
```
- Unknown `screenshare` settings are ignored. Reload sends the settings to the portal (`config` event) and new streams and negotiations use them. wm applies `stream-size`, `keepalive`, `hide-notifications` and `border`; the portal applies `max-fps`, `resize` and `remember`. `border = yes` is the default and reload applies it to existing shares.
- `direct`: policy for ext-image-copy-capture and wlr-screencopy clients. Default `ask`.
- `max-fps`: upper frame rate for every stream. `auto`: no user cap.
- `resize`: default window stream size mode. `fit`: fixed stream size, content scaled down and letterboxed. `resize`: stream follows the window up to its pool maximum.
- `stream-size`: default size of output, region and ultrawide streams. `auto`: `half` for sources wider than 3840 buffer px, else `native`. `1080p`: fit inside 1920x1080. Downscaling is a box filter in wm.
- `hide-notifications`: while any LIVE capture session exists, wm hides surfaces in the `notifications` layer namespace and panel pauses toast display and expiry. After the last session ends, still-open panel toasts return with their remaining display time. Reload applies this setting immediately.
- `remember`: `never` hides the picker's Remember control; persist_mode is always 0.
- `keepalive`: the portal resends the last buffer after this long without a frame. Default `off`.
- `exclude [preset] { }`: any number. Exactly one match key: `app-id`, `title` or `layer` (layer-shell namespace); `*` at either end; case-sensitive. Double quotes around the value are dropped and keep a `#` in it from starting a comment (`title = "*# draft*"`). `mode = mask` (default, solid fill) or `blur` (cosmetic frost; `app-id` rules only, else an error). Presets take no match key and only `mode = mask`: `password-managers` (app ids `org.keepassxc.KeePassXC`, `com.bitwarden.desktop`, `Bitwarden`, `1Password`, `org.gnome.World.Secrets`), `notifications` (layer namespace `notifications` and panel toasts). The rule name shown in the picker is the preset name or the match value.

Tooling:
- Errors: `file:line:column`, the source line with the word underlined, what was expected, and the nearest valid name when one is close. All errors in the file are reported, not only the first.
- `wm --check-config [file]` (alias `--check`): validate and exit 0/1. Starts nothing and writes nothing.
- Reload on save (inotify, no polling): a valid save or replacement of the config symlink applies at once. Workspaces keep their layout by name; a removed layout falls back to the first.
- Invalid file at startup: wm starts with the embedded default file. Validation mode exits with a failure.
- Invalid file on save: the running config stays; wm shows an on-screen banner (in-house bitmap font) and prints the same text to stderr. The banner lists each error in plain words: line number, the offending line with the word marked, what is wrong, and the fix or nearest valid name. It shows up to eight errors and a remaining count. Every save updates it; a valid file clears it.
- Banner: centered at the top, at most 70% of output width. Glyph scale 2 through 2560 px, 3 above. Headline gives the count; wrapped error groups have one blank line between them. Source is dimmed; the offending word uses the accent color.
- Missing launcher or terminal on shortcut: show the program name, setting and config path for three seconds, then restore any config errors.
- Wording: say what the user should type, not parser terms (`'colums' is not a setting here. Did you mean 'columns'?`, not `unexpected identifier`).

## Keybindings

`Mod` = Super; `--mod alt` makes it Alt; nested on a host without shortcut inhibit falls back to Alt. The table lists defaults overridden by `keybinds`; use `none` to remove one. Matching uses evdev keycodes and tracked modifiers.

| Keys | Action |
| --- | --- |
| Mod+Return | terminal (`foot`; `--terminal`, `WM_TERMINAL`) |
| Mod+Space | launcher (`lookapp`; `--launcher`, `WM_LAUNCHER`, e.g. `wofi --show drun`) |
| Mod+E | spawn files (see Files) |
| Mod+L | spawn lock (see Session lock) |
| Mod+Escape | spawn `osd power` (see OSD) |
| XF86 volume, mute, mic mute, brightness keys | start `osd` to adjust the setting and show its indicator (see OSD) |
| Caps Lock | toggles the seat's locked modifier and shows the new state (see OSD) |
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
| Mod+D, Alt+F4 | close focused window; only toplevels (xdg, X11) close: with a layer surface focused it closes the current workspace window, or nothing |
| Mod+Shift+E | exit wm |
| Mod+Shift+S | share switch: picker in switch mode for the newest switchable session |
| Mod+Shift+P | share private: toggle private mode |
| Mod+Shift+X | share stop: stop every capture session |
| Print | screenshot: picker in screenshot mode; the choice is saved as PNG |

## XWayland

- `--xwayland lazy` (default) reserves a display and starts rootless Xwayland on the first connection. `on` starts it at startup. `off` disables the display. Children inherit `DISPLAY` and `XAUTHORITY` when enabled.
- wm retains the display listeners after Xwayland exits. The next connection starts a fresh server. Session shutdown removes the sockets, lock and authority file.
- X11 toplevels share layout, borders, focus, close, fullscreen, workspaces and trace events with native windows. Transient, dialog and utility windows use their requested size. Override-redirect windows use X root coordinates. Units at output scale: see Scale.
- Client-provided frame extents (left, right, top, bottom in X units) use `_GTK_FRAME_EXTENTS` first and `_NET_FRAME_EXTENTS` as a fallback. The window geometry excludes these margins for borders, layout and hit testing. A floating window requested at W×H gets a tile of W-left-right × H-top-bottom, and X configure sizes include the margins. Changes apply live. An X-initiated edge resize starts from the current extent-adjusted tile and keeps the opposite edge fixed.
- Text clipboard transfers support `UTF8_STRING` and Wayland `text/plain` with optional UTF-8 charset, up to 240 KiB.
- Wayland clipboard: focused `wl_data_device` clients can set and receive any advertised MIME type. Clipboard selection survives focus changes while its owner is alive. X11 clipboard transfers use the text bridge.
- Wayland drag and drop: a client starts a drag from its pressed origin surface and can supply a drag icon. Targets receive enter, motion, leave and drop with the source MIME types and negotiated copy, move or ask action. Escape, release outside an accepting target or loss of the source cancels the drag. Cross-client DnD currently uses native Wayland surfaces.
- Data-control: `ext_data_control_manager_v1` and `zwlr_data_control_manager_v1` (v1), not gated by `screenshare.direct`. Devices see every selection change (owner: `wl_data_device` client, X11 text or data-control client) and may set or clear the selection without focus; a new owner cancels the previous source (`cancelled`). Offers carry the owner's mime types for any mime, not only text. Data-control sources are not mirrored to X11. Data-control devices also see and set the primary selection (ext v1, wlr v2; wlr v1 devices get no primary events) without focus.
- Primary selection: `zwp_primary_selection_device_manager_v1` (v1). Separate from the clipboard: own owner, own offers; setting one never changes or cancels the other. Only the focused client's `set_selection` is honoured (others ignored). A new owner cancels the previous source. The selection survives focus changes: the newly focused client's device gets the current offer (`selection(NULL)` when none). Offers carry the owner's mime types; an offer from before a focus change can no longer be received. The owner dying clears it. Primary is not bridged to the X11 PRIMARY selection.
- `--xwayland-keys rules` (default) matches the class component of `WM_CLASS` against pass rules. Matching unfocused windows receive targeted core X key events. `none` disables unfocused delivery. `all` sends every unfocused press and release through Xwayland's seat, including compositor shortcuts.

## Session environment

- The `stilra` Wayland session runs `stilra-session` with `DesktopNames=wm`. The wrapper imports its Wayland socket and desktop environment into D-Bus activation and systemd user services. Diagnostics go to the `stilra-session` journal tag and `$XDG_STATE_HOME/stilra/session.log` (default `~/.local/state/stilra/session.log`). Ctrl+Alt+Backspace exits even with custom bindings.

- wm sets for every child (spawned commands, autostart, companions, `wm-portal`), overriding inherited values: `XDG_SESSION_TYPE=wayland`, `XDG_CURRENT_DESKTOP=wm`, `WAYLAND_DISPLAY`, `NIXOS_OZONE_WL=1`, `ELECTRON_OZONE_PLATFORM_HINT=auto`. `DISPLAY`, `XAUTHORITY`: see XWayland.
- `wm-portal` at startup, after claiming its bus name: pushes the same variables with D-Bus `UpdateActivationEnvironment` and systemd user `SetEnvironment`, then `TryRestartUnit xdg-desktop-portal.service` once if the service is active and `/proc/<MainPID>/environ` lacks `XDG_CURRENT_DESKTOP=wm`.
- App scopes: after spawning a `start` command, wm sends `scope_request(pid, desktop_id)` to the portal, which calls systemd `StartTransientUnit` for `app-wm-<desktop_id>-<random>.scope` (16 hex digits) with `PIDs`. `desktop_id`: the `app` label, escaped per systemd unit-name rules (`-` becomes `\x2d`). The frontend derives the app id from this scope; it needs `<desktop_id>.desktop` in its data dirs, no dot required (`docs/research/2026-12-04-xdp-portal-contract.md`). `terminal` and `launcher` are not scoped (children inherit scopes); apps started from them or elsewhere have app id "": no Remember.
- Portal started but not ready yet: scope requests wait for `ready` (at most 64). No portal running (crashed, respawn pending): dropped.
- Portal command: `WM_PORTAL` (command words); unset: sibling `wm-portal`, else `wm-portal` in `PATH`; empty or absent binary: sharing and screenshots stay off.
- `wallpaper` and `panel` companions: sibling binary, else `PATH`. Both read the shared config. `panel = off` and `wallpaper = off` disable them (`panel { enabled = no }` too). Absent: feature off.
- `lock --watch` companion (lock screen service): same rules; started with the panel, off under `WM_TEST_COMPANIONS=off`. The idle `lock` stage runs plain `lock`. `lock --idle` needs no wm support: the stage covers it.

## Floating

- A window is tiled or floating, per window. Floating windows keep their own position and size, stack above tiled ones, and stay on their workspace. Focus or click raises.
- `Mod+T`: toggle floating on the focused window.
- `Mod+Left button` drag on any window: it becomes floating if tiled and follows the pointer.
- `Mod+Right button` drag: resize from the corner nearest the pointer; a tiled window becomes floating first.
- Client title bars (client-side decorations): `xdg_toplevel.move` and `.resize` requests do the same as the Mod drags, so dragging a title bar floats and moves the window. `set_maximized` returns it to tiling; `unset_maximized` floats it. Minimize is ignored. X11 `_NET_WM_MOVERESIZE` maps the same way.
- Size on first float: the client's preferred size (configure 0x0), centered under the pointer for a drag, on the output for `Mod+T`. Later floats restore the last floating geometry.
- Back to tiling: the window returns to its previous slot if it still exists, else the last slot.
- While moving a floating window with the left button, press Shift to toggle the placement preview. Releasing Shift leaves it on. Press the key again or press Escape to turn it off and continue moving. Release the button with the preview on to tile at the highlighted slot with the retile animation. With the preview off, the window stays floating.
- The preview uses the workspace shown on the output under the cursor. It inserts next to the nearest tile on the cursor’s left or right half, or top or bottom half when the two slots share a column. An empty tiled workspace uses the full usable area with outer gaps, even with kept-empty columns. The highlight glides and fades beneath floating windows, with a translucent accent fill, 6 logical px corners and a 2 logical px outline in the active outline color.
- Set `tile-drag-key` in the `window` block. `Shift` (either Shift key) is the default. Named keys and evdev `code<N>` work. Escape always cancels.
- Floating automatically: windows with a parent (dialogs), windows whose min and max size are equal, and apps with `floating = yes` in their `app` block. Dialogs center on their parent.
- Limits: client min/max size respected; at least 32 px of the window stays on the output.
- `Mod+Arrow` picks floating and tiled windows alike by geometry. For overlapping windows, use center direction; ties prefer the nearer center. `Mod+Shift+Arrow` on a floating window moves it by 5 % of the output. Fullscreen works on floating windows.
- Drags never wait for the client: the window moves with the last committed buffer; resize configures are throttled to one in flight.
- The border hugs the committed window geometry (the whole buffer without one), not the configured size: a resize drag asks for a size clamped to the client's min/max, and the border follows once the client commits its answer (size increments may make it smaller).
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
- Blur regions: `ext_background_effect_manager_v1` (blur capability) lets any surface (layer surface, popup, subsurface, window) set a surface-local blur region; double-buffered, applied on commit, clipped to the surface, removed by `set_blur_region(null)` or destroying the effect object (next commit). Pixels in the region get the blurred backdrop behind them, radius 28, no frost. A window `blur`/`frost` setting outranks the region; fullscreen windows ignore it. Samples clamp to the region's bounding box: what lies beside the region never changes the blur and never recomputes it. Errors: `background_effect_exists` for a second object on one surface, `surface_destroyed` for a request after it. Saturation boost: not implemented.
- Cost rules: blurred backdrop is cached per window and recomputed only where the content behind it changes; a static desktop composes with zero blur work. Frame budget at 5120x1440@120 holds while a blurred window moves or its backdrop animates; if it cannot in software, blur quality drops (smaller internal resolution) before frames are missed.
- When running with the software renderer, a large blur over one opaque wallpaper can run in the background. Cold blur uses the solid desktop background beneath the translucent surface while the filter runs. A large wallpaper update uses the current unblurred wallpaper until the filter catches up. Completion repaints the affected area when the filtered backdrop generation matches.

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
- wm starts the sibling `wallpaper` executable or searches PATH. It starts without a block, with the defaults above and no image (solid color); a block overrides them and `wallpaper = off` disables it. A changed block restarts it, removal returns to defaults, and an unchanged block preserves it. A failed child gets one retry, then stderr and an on-screen notice. Each exit prints `<name> exited with <status>` on stderr.
- Idle: zero wakeups between slideshow changes; no redraw outside transitions.

## Animations

```
animations {
    enabled   = yes            # yes | no; `animations = off` is the same as enabled = no
    speed     = 1.0            # 0.1..10; durations are divided by it
    open      = ease-out 160ms # <curve> <duration> | off
    close     = ease-out 140ms
    retile    = ease-out 180ms
    workspace = ease-out 200ms
    focus     = ease 150ms
}

theme {
    outline-active   = #44a4da     # #rrggbb or #rrggbbaa
    outline-inactive = #363e44
}
```

- Curves: `linear`, `ease`, `ease-in`, `ease-out`, `ease-in-out` (CSS cubic-bezier). `off` or `enabled = no` makes that change instant. A valid reload applies to animations started after it.
- Open: the window fades 0 -> 1 and scales 92 % -> 100 % about its tile center, starting at its first buffer. It has keyboard focus and input from that moment.
- Close: the client and surface go at once; a snapshot of the last buffer fades out and shrinks to 92 %. Windows hidden from screen sharing, held for direct presentation, fullscreen or being dragged close instantly.
- Retile: when a tiled window's rectangle changes (open, close, swap, layout switch, reserved space), it moves from the rectangle drawn now to the new one. While it animates and the client has not committed the new size, its current buffer is stretched over the animated content area; after the animation, edge padding applies as in Behavior.
- Workspace switch: the old workspace's windows slide out and the new one's slide in horizontally, from the right for a higher number, from the left for a lower one.
- Focus: the border color fades between `outline-inactive` and `outline-active`; only border strips are redrawn, window content and blur caches are untouched. Translucent outline colors blend over what lies beneath.
- No animation while an interactive move or resize follows the pointer, or for fullscreen windows (enter, exit, open, workspace): direct presentation starts at once. Floating windows do not retile.
- Animations advance once per frame on the existing frame clock; input never waits on them. With none running, nothing wakes. Each frame damages only the old and new animated rectangles (border strips for focus). While a window moves, direct presentation and frame-image composition stay off. Vulkan draws moving and fading windows, closing snapshots and windows sliding out.
- Tests: `WM_TEST_TIME_SCALE` divides durations; `WM_TEST_ANIMATIONS=off` forces animations off (flow default); `WM_TEST_ANIMATION_FRAMES=<dir>` writes every software frame as PPM; `--dump` requests wait until animations rest.

## Panel

Separate process `panel` (`packages/panel/panel`), a left-docked rail and drawer on the `zwlr_layer_shell_v1` top layer. Layout, sizes, states and interactions: `design/panel/README.md`; reference renders `design/panel/dark.png`, `expanded.png`. Interaction design: `design/panel/rail.md`. Rail top to bottom: workspace switcher (one column of pills: occupied and active workspaces plus the lowest empty one), separator, app section, status group, clock. Every rail control keeps its design size on any output height: app tiles that would reach the status group (or the LIVE chip) are hidden from the end.

```
panel {
    font      = Noto Sans       # family name or path to .ttf/.otf
    mono      = Noto Sans Mono
    clock     = 24h             # 24h | 12h
    week      = iso             # iso | none: week numbers in the calendar
    dock      = foot firefox files      # bookmarked apps (desktop file IDs, in order); unset: first installed terminal, browser, file manager (prefers files)
    icon-theme = Papirus-Dark   # freedesktop icon theme for app icons
    enabled   = yes             # no: wm does not start the panel; `panel = off` at top level does the same
}

theme {                         # shared UI colors; #rrggbb or #rrggbbaa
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
    rec            = #f2555a    # LIVE chip
    on-rec         = #ffffff
    success        = #4cc38a
    outline-active    = #44a4da
    outline-inactive  = #363e44
    banner-text       = #f0ede7
    banner-muted      = #aaaeb1
    banner-accent     = #ffbf5a
    banner-background = #1e2128
    lock-background   = #14161c
    greeter-background = #161922
    lock-scrim        = #00000060
    overlay-scrim     = #00000066
    region-scrim      = #0000008c
    region-guides     = #ffffff55
    loupe-outer       = #000000
    loupe-inner       = #ffffff
    share-separator   = #181818
    desktop-background = #15181e
    bell-flash        = #ffffff30
}
```

- Panel reads the `panel` and `theme` blocks from the wm config file (same path rules and syntax as `## Config`). Unknown keys or bad colors: warning on stderr, default kept.
- Config change (file rename/write completion): panel re-reads and redraws without restarting. wm starts the sibling `panel` executable (else `PATH`) unless `panel = off` or `enabled = no`, passing `--config <path>` when a config file exists. Turning it off stops the child. Editing either block keeps its PID. Exit and retry follow the wallpaper rules. Panel starts and draws when `org.freedesktop.Notifications` has another owner; notifications stay off until the name frees.
- Surfaces: rail reserves 80 px (margin 8 + `exclusive_zone` 72; wm adds the anchored-edge margin to the zone like sway and Hyprland), LEFT|TOP|BOTTOM anchor. Drawer opens by resizing the same layer surface (no reflow). Popovers and workspace preview are `xdg_popup` children. Blur behind glass: the rail sets the rounded glass (20 px corners, rows of rectangles) as `ext_background_effect_manager_v1` blur region when blur is advertised, else plain glass; it re-sets it when the surface height or the capability changes.
- Data: workspaces from `ext_workspace_manager_v1`; windows, focus and activation from `zwlr_foreign_toplevel_manager_v1`; read-only title, app ID and stable per-map identifier from `ext_foreign_toplevel_list_v1`. Both list native and managed XWayland windows. Minimize requests are ignored (wm has no minimized state); per-workspace layout sketch and tiling mode (plus mode toggle) from `wm_panel_v1` (wm private protocol, `libs/protocol/panel-protocol/protocols/`). Clock, calendar from `/etc/localtime` (TZif, in-house). Network (NetworkManager), Bluetooth (BlueZ), battery (UPower), brightness (logind + sysfs backlight), media (MPRIS), notifications (panel owns `org.freedesktop.Notifications`) over in-house D-Bus (`libs/protocol/dbus`). Volume via the PipeWire Pulse socket; on hangup the volume control hides, and the panel reconnects and resyncs when the socket reappears (also when absent at start), watched by inotify: no timers, no retries, 0 wakeups while down. A rail control shows only while its hardware or service exists, and appears or vanishes live from the existing D-Bus signals and watches (no timers, no polling); the rail reflows without gaps. Wi-Fi: NetworkManager lists a wireless device (wired-only machines show the Ethernet state only). Ethernet: a wired device. Bluetooth: an adapter. Battery: UPower aggregate device present with battery type. Brightness: a backlight. Volume: a PipeWire sink. Media: an MPRIS player. Missing service: its controls are hidden; panel keeps running. Drawer tiles follow the same rule (Do not disturb and notifications need the notification service; the system tile always exists): absent tiles take no space, the rest pack, and tiles appear or disappear live on hotplug.
- Dashboard (drawer, status group chevron or Super+S): header with the battery pill (only with a battery); full-width volume and brightness sliders (icon button left mutes volume, track click or drag sets, wheel steps 5 %); two-column pill toggles (Wi-Fi, Ethernet, VPN, Bluetooth, Do not disturb, Night light; a lone last tile spans the row) whose left part switches and whose chevron part expands; media card and notifications row; with no controls a "No controls available" note. Active tiles take the accent fill. A chevron opens the detail card inline as a full-width card directly under that row, pushing rows below (accordion: one card, chevron points up while open, height animates); cards hold a header (round icon, title, switch for Wi-Fi, Bluetooth, notifications) and list rows (Wi-Fi networks with signal, lock, check, inline password field; Bluetooth discovery, device state, pairing with passkey confirmation or PIN entry, connect, disconnect and trust; Sound output and microphone selection, default microphone volume and mute, and per-app volume sliders; VPN profiles; Ethernet link info; notifications with actions, Mark read, Clear all). A rail status icon opens the dashboard with its card expanded. No clock or calendar. Esc closes the card, then the dashboard. Interaction spec: `design/panel/dashboard.md`.
- Dashboard header (`wm_panel_v1` v6): Lock and Power appear when their commands are available and run the same actions as the default shortcuts.
- Color control (`wm_panel_v1` v3): events `brightness(percent)` and `night_light(on, kelvin)` on bind, after a request and after a config reload; requests `set_brightness(percent 10..100)` and `set_night_light(on, kelvin 1700..6500, 0 = configured or 3400)`. Out of range requests are ignored. A request overrides the config (night light always on, no schedule) until the next config reload, which restores the config and sends the events. The dashboard slider uses logind for a hardware backlight, or wm output brightness when no backlight exists. The Night light tile shows On, Off, or Scheduled (v5 schedule event). Trace: `panel-brightness <percent>`.
- Calendar popup: the rail clock or Super+N opens an `xdg_popup` with big time, long date and the current month (week numbers with `iso`). Prev/next buttons, wheel up/down and Left/Right/PageUp/PageDown change month. The Today pill returns to the current month. A click on a day selects it. A click on empty space clears the selection. Escape or the clock closes it. Opening it closes the dashboard and the reverse.
- Outside clicks dismiss open panel popups and the dashboard.
- Dashboard header: the battery pill sits on the left when a battery exists. Lock and Power sit on the right, with no gaps for unavailable helpers. `wm_panel_v1` v6 advertises availability on bind and accepts session action requests. Lock starts `lock`, and Power opens `osd power`. Click or use keyboard focus and Enter/Space. Both actions close the dashboard.
- Clicking the rail playback icon opens its popover. It wraps the MPRIS title in pages of three lines. Up and Down change page. A new track title returns to page one. The dashboard media card shows the track and transport buttons.
- Rail input: left click on a pill switches workspace (`ext_workspace` activate and commit, wm traces `action workspace`); left click on an app tile starts the installed app when it has no window (`stilra-desktop` launch, detached), else focuses its first window, the next one when it already has focus (`zwlr_foreign_toplevel` activate); middle click starts another instance. Bookmarks not installed are skipped; running apps without a bookmark follow the bookmarks, no `.desktop` entry: round badge with the app initial and no launch.
- App icons: app tile icons from the installed freedesktop theme (`icon-theme`, default Papirus-Dark, then Papirus, `Inherits`, hicolor); theme files never in the repo. Lookup: app ID -> `<id>.desktop` in XDG data dirs (case-insensitive, reverse-DNS suffix) -> `Icon=` -> theme dirs ranked by Size/Scale/Type, then `pixmaps`; no entry: app ID is the name. Lookup and cache live in `libs/toolkit/icons`; PNG (`stilra-image`), SVG (`stilra-svg`: no filters, text, masks, dashes), drawn at 32 px x scale. Index read when the first icon is wanted; a theme root with a valid `icon-theme.cache` (GTK format, not older than the root) is searched through it and is authoritative; roots without one skip missing directories. Loading runs in steps of about 100 `stat`s, one step per idle turn (no threads), so a miss never stalls input for more than a step; the finished icon repaints its widgets only. Cache: 128 entries, 4 MiB, LRU, remembers misses. Not loaded or missing: built-in symbol, else generic glyph. Every app icon, theme or built-in, sits centered in the 32 px inner square of the shared 44 px tile background. `icon-theme` change rebuilds the dock, no restart.
- Rendering: in-house anti-aliased vector rasterizer and icon set (`libs/toolkit/raster`), in-house TrueType/OpenType text with variable-weight support (`libs/toolkit/font`). Small text on integer glyph origins aligns its dominant vertical edge to the physical pixel grid. Premultiplied ARGB8888 `wl_shm` buffers, damage per changed widget. Desktop layout changes move reusable pill and tile pixels in place and repaint changed widgets and exposed areas.
- Idle: zero wakeups except the minute tick (clock) and service events. Redraw only damaged widgets. No polling of sysfs or services.
- Keyboard: Super+N opens the calendar popup, Super+S the dashboard (wm keybind actions `panel clock` and `panel status`, delivered over `wm_panel_v1`); arrows move focus, Enter/Space toggles, Esc closes innermost surface. Tab and Shift+Tab move dashboard and card focus. Focused sliders show the theme focus ring. Arrows step 5 %, Page Up and Page Down step 10 %, and Home and End set the endpoints.

## OSD

The optional `osd` component shows a bottom-center indicator for volume, brightness, microphone mute, Caps Lock and keyboard layout. The indicator updates in place and hides 1.5 s after the last change. Switching the configured layout by shortcut or through the panel shows its name. Caps Lock reports the seat's locked modifier after the press. The native backend seeds it from the keyboard or console LED, and the nested backend receives the host modifier state. Initial state sync opens no popup. Both indicators stay silent when `osd` is absent.

`osd volume-up|volume-down|mute|mic-mute|brightness-up|brightness-down` adjusts the default Pulse device or backlight. Volume and brightness step by 5%; volume-up unmutes. Missing services log to stderr. `osd caps [on|off]` reads the keyboard LED when no state is passed. `osd layout <name>` shows the layout name.

`osd power` opens the power menu with Lock, Log out, Suspend, Restart and Power off. Lock starts `lock` or calls logind, Log out sends SIGTERM to wm, and the other actions call logind. Log out, Restart and Power off ask for confirmation. Escape backs out of confirmation or closes the menu. Clicking outside dismisses it.

## Files

The standalone `files` client implements list and grid browsing with thumbnails, navigation, path entry and completion, filtering, theme reload, Places, editable bookmarks with GTK file sync, drive discovery and operations, terminal launch, and background file operations. Later behavior is tracked by slice in `design/files/README.md`. Threads: `decisions/0005-files-worker-lanes.md`.

- Start: `Mod+E` (`spawn files`), panel dock (`files.desktop`), or `files [--config FILE] [path]`. The first instance owns `org.freedesktop.FileManager1` on the session bus. Later invocations send `ShowFolders` to that owner and use its config. The installed D-Bus service starts `files --dbus-activate` when needed. It opens only the windows requested by callers and exits when the last window closes. `ShowItems` reveals local file URIs in their parent folders. `ShowItemProperties` also displays a properties summary. Without a session bus, CLI launches run independently.
- Reads `files`, `theme`, panel font settings and top-level `terminal` from the wm config file (same path rules and syntax as `## Config`, `stilra-config` reader). Unknown keys or bad values: warning on stderr, default kept. Config change: re-read and redraw, no restart. Colors: `theme` tokens only (design Colors table).

```
files {
    view             = list      # list | grid
    sort             = name      # name | size | modified | type; " desc" reverses
    folders-first    = yes
    hidden           = no
    grid-size        = 144       # 96 | 144 | 192
    single-click     = no
    thumbnails       = local     # local | all | none
    thumbnail-max    = 64MB      # larger files keep the type glyph
    thumbnail-pixels = 50MP
    thumbnail-cache  = 256MB     # disk cache cap, LRU
    terminal         = inherit   # inherit: wm terminal resolution; or a command line
    extract-here     = smart     # smart | flat
    compress-format  = zip       # zip | tar.gz | tar.xz | tar; successful choice written back
    compress-level {             # unset: bsdtar defaults; no dialog control
        zip  = 6                 # 0..9
        gzip = 6                 # 1..9
        xz   = 6                 # 0..9
    }
    archiver         = bsdtar    # libarchive bsdtar: command name or path
    bookmarks        = gtk       # gtk: $XDG_CONFIG_HOME/gtk-3.0/bookmarks | own: $XDG_STATE_HOME/wm/files-bookmarks
    translucent      = no
    devices {
        hide           = /boot /efi   # mount points or labels
        show-unmounted = yes          # needs UDisks2
    }
    keys {
        Ctrl+Alt+T = terminal
        Ctrl+D     = none             # remove a default binding
    }
}
```

- State, not config: `$XDG_STATE_HOME/wm/files` (window size, sidebar width, collapsed sections, per-folder view/sort for 512 folders, LRU).
- View: use the header switch or Ctrl+1/2 for list/grid. Grid uses two-line filenames and arrow-key movement by tile. Ctrl++/− or Ctrl+wheel changes the grid size. The grid background menu offers sorting.
- Thumbnails: PNG, JPEG, PPM, GIF (first frame), BMP, ICO (largest entry with supported headers) and still WebP (lossy and lossless with alpha), with glyphs for excluded, oversized or undecodable images. Local scope skips network and removable mounts. Every scope skips the cache and Trash. The loader serves visible items before prefetching one screen in the travel direction. A change to a source file invalidates its tile.
- Devices groups filesystems by drive and opens the largest mounted filesystem, or mounts the largest filesystem on an unmounted drive. Unmount detaches the drive's filesystems. Eject detaches them and powers off a removable drive when supported. An inline busy error shows a blocking process when visible in procfs and offers a terminal at the affected mount point.
- Data sources, all in-house except the archiver (details: design Data sources): `read_dir` + batched `statx` on the loader lane; inotify on the shown folder and Trash; `$XDG_CONFIG_HOME/user-dirs.dirs`; `/proc/self/mountinfo` re-read on `EPOLLPRI`; `/sys/class/block` and `/dev/disk/by-label` for drives; `statvfs` on the loader; UDisks2 on the system bus for unmounted drives, mount, unmount, eject; freedesktop Trash spec; `globs2`, `.desktop` and `mimeapps.list` for Open with; thumbnails via `stilra-image` with a disk cache under `$XDG_CACHE_HOME/wm/files`.
- Archives: external `bsdtar` (`archiver`); RAR retried with `unrar` from `PATH` when bsdtar fails. Extract lists first (`bsdtar -tvf`), extracts into a fresh temp folder inside the destination (`-x -v -C`, never `-P`), removes escaping symlinks, then renames into place without replacing. Compress creates zip, tar.gz, tar.xz or tar with `bsdtar -a -c` and renames into place without replacing. Undo removes the created archive. Both jobs report progress in the footer and clean staging after SIGTERM cancellation. Archiver missing: archive menu items disabled, tooltip "Install libarchive (bsdtar)". Details: design Dialogs and Archive extraction.
- Flash to drive: right-click a regular `.iso` or `.img` file, or `.img.xz` when `xz` is on PATH. Compressed images expand to an unnamed temporary file before target selection. The dialog shows image name and expanded size, tracks eligible removable drives as they connect, excludes system and protected mounts, and disables targets smaller than the image. Confirm the named drive before UDisks2 unmounts it and opens it exclusively. Writing and byte-for-byte read-back report progress, speed and time remaining. Cancel stops further work at a chunk boundary, leaving any bytes already written. A disconnected target fails the job. The result offers safe eject when supported.
- Idle: zero wakeups. Wake sources: Wayland fd, inotify, mountinfo, D-Bus, completion eventfd, signalfd. Timers armed only while needed (key repeat, drag hover-open, tooltip, free-space coalescing, slow-disk notice, second-buffer release). No polling. Main loop file I/O: config, fonts at start, procfs mountinfo only; the rest runs on worker lanes.
- Copy and cut publish local file URIs as `text/uri-list` and `x-special/gnome-copied-files`. Paste and Paste into queue a copy or move based on the clipboard data. Cut rows dim until paste, Escape or selection replacement. Dragging files between Wayland windows offers local URIs. Files accepts drops in the list and on sidebar folder or device targets. Ctrl requests copy and Shift requests move. Device targets copy.
- Open extracts archives and uses the configured MIME handler for other files, or shows Open with when no handler is configured. Open with lists registered handlers with the default first. Other application filters the installed applications by name and can save the selection in the user's `mimeapps.list`. The loader resolves handlers and the operations lane saves defaults and launches applications.
- Properties shows the path, size, item counts, modification time, read-only permissions, filesystem, mount and available drive model. PNG and JPEG show header dimensions and JPEG adds available EXIF date and camera. The loader sums directories without following symlinks. Change notifications refresh the popover for the first 1024 directories watched during each scan.
- Copy, move, rename, new folder, trash, confirmed permanent delete, extraction and compression run on the operations lane. The footer opens the queue sheet. Name conflicts pause the queue for Skip, Keep both, Replace, or Merge for two folders. Extraction offers Skip, Keep both and Merge. Undo and redo cover copy, move, rename, new folder, trash, extraction and compression. Copy, extraction and compression stage their output before publication. Undo sends each created item to Trash so redo can restore it.
- Keyboard (full table and `keys { }` action names: design Keyboard): Enter open, Shift+Enter extract to folder, Backspace/Alt+Left back, Alt+Up parent, Ctrl+L path, typing filters, Ctrl+1/2 list/grid, Ctrl+H hidden, F2 rename, Del trash, Shift+Del delete (confirm), Ctrl+Z undo, Ctrl+D bookmark, Ctrl+Alt+T terminal here, Alt+Enter properties, Esc closes the innermost.

`WM_FILES_TRACE=1`: trace lines on stderr, one per event.

| Line | When |
| --- | --- |
| `files-ready` | first frame presented |
| `files-listed n=<entries>` | listing of the shown folder complete |
| `files-update n=<changes>` | coalesced inotify changes applied (at most one per frame) |
| `files-op-done kind=<copy\|move\|trash\|delete\|rename\|new-folder\|undo\|redo\|extract\|compress> status=<ok\|error\|cancel>` | operation job finished |
| `files-archiver <ok\|missing>` | archiver looked up (loader lane) at start and on config change |
| `files-compress-dialog` | archive name and format dialog opened |
| `files-menu-ready` | context popup configured |
| `files-free mount=<path> free=<bytes>` | statvfs result applied |
| `files-thumbnail hit=<0\|1> ns=<duration>` | tile result applied, with elapsed loader time |
| `files-thumbnails-filled ns=<duration>` | visible thumbnail work complete and last damaged frame presented |
| `files-thumbnails-flushed` | loader finished the cache flush |
| `files-idle timers=<armed>` | main loop blocks |

## Backends

- `--backend headless [--size WxH]`: renders to memory; input via `zwp_virtual_keyboard_v1`. Used by agents, tests, benchmarks.
- `--renderer software|vulkan|auto` defaults to software. Explicit Vulkan renders headless SDR and HDR outputs and falls back per frame for direct frames, captures requiring hidden-surface underlays and diagnostic overlays. Tuned SDR keeps an untuned scene attachment for capture. A fragment shader converts damage using brightness, night temperature, display primaries, vividness and the ICC channel response. HDR output: the SDR scene composes as on software, a light pass converts damage to output light (RGBA16F) with output-path HDR surfaces drawn from their native images and blended in light, and an encode pass writes ten-bit PQ codes; dumps read those, within one code of software (two with blur). Blur, frost and blur regions run on the GPU: backdrops are rebuilt from the surfaces below (as in software) and match software within two levels. Screencopy and portal output captures copy the scene into reusable host staging on the frame submission. HDR captures also copy the PQ image. The render fence gates publication of damaged pixels. Dumps transfer through staging. `WM_VK_RENDER_NODE` selects a render-node path or `0` for lavapipe. Automatic selection follows ADR 0003.
- Device lost: a failed frame submit or draw, a frame fence that reports `VK_ERROR_DEVICE_LOST` when it signals, or a lost dma-buf import drops the Vulkan renderer: wm logs `gpu: device lost (<cause>); software rendering` once, traces `gpu-device-lost`, frees every Vulkan object, completes the frame in flight as presented, and repaints the whole output in software in the same loop turn. Every surface keeps its pixels (shm and CPU-mappable dma-bufs always hold them; sampled GPU dma-bufs are copied back through the copier, until that lands they show their previous pixels, a failed copy shows black as `dmabuf-copy-failed`). A copy that reports a lost device re-advertises dma-buf feedback with linear modifiers only. Capture and screen sharing read the software frame and continue. Surfaces that map while Vulkan may return keep their own pixels. `--gpu-retry COUNT[:SECONDS]` (default `1:5`; `0` never retries; `WM_TEST_TIME_SCALE` divides the delay) reopens Vulkan after the delay: wm logs `gpu: Vulkan restored`, traces `gpu-restored`, re-advertises the copier's modifiers and repaints on Vulkan; a failed retry waits again while retries remain. Test hook: `WM_TEST_DEVICE_LOST=<submit|fence|import|copy>:<file>` fails that point once, as a lost device, the first time it is reached while `<file>` exists (the file is removed).
- `--planes default[,overlays=N][,cursor=off|SIZE][,primary=FMT+FMT][,noscale][,tiled]` (headless only): plane planner against fake caps. Default: primary and 1 overlay take LINEAR XR24/AR24/XR30/AR30 (overlay also NV12/P010 with limited-range BT.601, scaling), 64x64 AR24 cursor plane, at most 4 overlays; `tiled`: planes take every modifier of those formats. Per frame, top down: an opaque plain layer covering the output goes to primary scanout when nothing composed is above it, the primary accepts its format and the cursor is on its plane; else composed, layers below hidden. Other opaque plain layers with no composed content above them take free overlays. Translucent layers, effects (cover the output), colour mismatch, inverted buffers, colour representation, banner: composed. The direct path presents only the planned primary surface. Overlays are ordered by zpos; a lower layer takes a lower plane. A (plane, format, modifier) refused at import or test is never planned on that plane again.
- `--kms-fake default|reject=PLANE:FOURCC[:MOD],noimport=FOURCC` (with `--planes`): runs KMS scanout against a fake device. Overlay and cursor planes then take dma-bufs only. Traces each changed request (`kms`), each TEST_ONLY (`kms-test`) and each refusal (`kms-reject`). With `--renderer vulkan`, composed frames render into GPU scanout targets: three exported images (XR30 for HDR, XR24 or AR24 for SDR; modifier from the primary plane's formats intersected with Vulkan export support, any with `--planes tiled`), imported as framebuffers (`kms-gpu-targets <FOURCC>:<MOD> 3`) and shown on the primary plane with the render sync_file as `IN_FENCE_FD` (`kms primary=gpu`), no CPU wait. Images rotate; one frees when the flip after it completes. Each frame repaints its own damage plus what its image missed since last rendered. A failed modifier match, import or TEST_ONLY (`kms-gpu-targets off: <reason>`) or a lost device keeps composed frames on the dumb buffer; a restored renderer makes new targets. KMS with explicit Vulkan uses the same primary targets after the initial modeset. Frame callbacks and presentation feedback follow the KMS flip or vblank. A software cursor keeps composition on the dumb buffer.
- `--scanout auto|off` (KMS, default off until the [hardware run](hardware-test.md#direct-scanout-unverified-on-hardware)): plans planes from device caps (IN_FORMATS, zpos above primary, cursor size cap). Client dma-bufs scan out as cached framebuffers with their acquire fence as `IN_FENCE_FD`. A dma-buf planned for a plane (primary or overlay) latches without a CPU fence wait and is not copied; a GPU (non-mappable) dma-buf also skips the Vulkan copier, and may map a surface that way. Its pixels are copied only when composition, a refused plane or a frame dump needs them: CPU-mappable buffers on the CPU, GPU buffers by an asynchronous Vulkan import that waits on the fence on the device (until it lands the surface shows its previous pixels or black; frame dumps wait for it). Unmapping or closing a scanned-out surface copies nothing. Composition skips surfaces on overlay planes and damage inside an opaque overlay. Other dma-bufs wait for their fence before the commit applies. A changed layout is checked with TEST_ONLY; a refusal blacklists the lowest overlay, then the primary, and the frame composes. Shm on the primary plane keeps the copy path. While a client buffer is on the primary plane nothing is composed; captures keep composition. With `--dry-run` it prints the plane model.
- Headless reads `WM_TEST_TIME_SCALE` once at startup (positive integer divisor, default 1). Scales shortcut notices, shutdown deadline, stall watchdog, autostart delays and screen sharing timeouts (see Screen sharing). Frame pacing uses real time.
- `--backend kms` takes control of the calling process’s local logind seat, leases DRM and evdev descriptors, and presents on one connected output. A completed page flip disarms the ten-second startup deadline. Pause suspends device use and resume accepts replacement descriptors. Fatal display errors end the session. `--dry-run` still reports the plan. Add `--kms-snapshot DIR` for device-free planning.
- KMS HDR scanout (hardware unverified): `--dry-run --hdr on` reports PQ/BT.2020 XR30 properties, previous values and SDR fallback reasons. Live scanout converts directly into XR30 buffers, supports VRR, and retries in SDR if the HDR modeset fails. VT release and exit restore the saved connector values.
- `--backend nested`: window on a host compositor via `wayland-client` + `wl_shm` or exported Vulkan dma-bufs; input from the host seat. Logical window size: `--size` sets the initial size (no pin: a host that sizes windows, like a tiling wm, wins); else the host first configure size (80% of the host first output, else 1600x900, as fallback). Then it is resizable down to 320x200: every host configure with a size (drag, maximize, fullscreen, tiling) resizes the output live: new frame and host buffers, damage all, `wl_output` mode and `xdg_output` logical size resent, layers (panel, wallpaper) and windows relaid out at the new size, host pointer position clamped, notice banner dropped, running screen captures stopped. Trace `output-size <w>x<h> logical <w>x<h>`. Input capture: a click in the window inhibits host shortcuts (`zwp_keyboard_shortcuts_inhibit_v1`), locks the host pointer (`zwp_pointer_constraints_v1`, oneshot) and moves the nested cursor by relative motion (`zwp_relative_pointer_v1`), clamped to the output; the click also reaches the nested wm. Cursor: until the host confirms the lock the host draws the pointer and the wm cursor shape goes to the host (`wp_cursor_shape_v1`, re-sent on each host `enter`). Once locked the host cursor is hidden (`wl_pointer.set_cursor` with a null surface, re-sent on each host `enter` serial) and the nested wm draws its own cursor (the `cursor-shape` image) as a software overlay on the host-visible buffers only: a move damages the old and the new sprite rectangle, and client buffers compose instead of presenting directly while captured; never a double cursor. On release the wm sets `zwp_locked_pointer_v1.set_cursor_position_hint` to the nested cursor position, commits, unlocks, and sends the cursor shape again so the host cursor returns. `nested-host-key` (press and release swallowed), host keyboard leave, inhibitor `inactive` or host `unlocked` releases. Title: `Stilra — click to capture`, `Stilra — <key> releases`, or `Stilra` without capture. Stderr: `wm: input captured; <key> releases` on host `active`, `wm: input released`. Host without shortcut inhibit: `Mod` Super becomes Alt with one stderr line, no capture. `just desktop` (owner only) runs the whole desktop nested; see README. Explicit Vulkan with `--hdr on` exports the ten-bit PQ encode attachments to a host supporting XR30 and BT.2020/PQ color descriptions. The render fence becomes the dma-buf write fence. Host buffer releases permit reuse and host frame callbacks pace presentation.
- Nested host scale follows the window live. Buffers use `round(logical size × host scale)` per axis with a logical viewport destination. Without both fractional-scale and viewporter, use `wl_surface.preferred_buffer_scale` or the highest entered `wl_output.scale` with `set_buffer_scale`. The inner output defaults to host scale. An explicit `output { scale }` overrides the inner scale, including on reload. Host pointer positions and relative motion convert from logical units to canvas pixels. The cursor unlock hint uses host logical units.

## HDR

Headless `--hdr on` advertises BT.2020 PQ with configured peak, minimum and reference white (defaults 1000, 0.005 and 203 nits). It converts damaged SDR spans to 10-bit PQ. Unobscured opaque color-managed surfaces convert directly to output space, with EETF tone mapping for content above output peak. Matching fullscreen 10-bit images copy unchanged. Translucent HDR images blend over the output in linear light. Overlapping higher SDR layers, blur and opacity effects use an 8-bit tone-mapped SDR image in normal stacking order. With `--hdr off`, all HDR surfaces use this SDR path. A reference-white change converts the full frame. Frame dumps use binary PPM with maxval 1023 and two big-endian bytes per RGB sample. Default `--hdr off` dumps 8-bit RGB.

Color tuning (`output` block keys; HDR outputs convert in the PQ stage, SDR outputs in the SDR stage below; live on reload):
- `vividness = 0..100` (percent, default 0): stretches SDR sRGB content from the sRGB gamut toward the output gamut; 100 maps sRGB primaries to the output primaries. HDR and wide-gamut content untouched.
- `brightness = 10..100` (percent, default 100): scales SDR reference white (`reference-white` × percent, advertised to clients too). HDR content keeps its absolute PQ signal. SDR outputs: scales output light (below); the backlight stays the panel's (logind), wm never writes it.
- Night light: `night-temperature = 1700..6500` (kelvin, `K` suffix optional; absent = off) scales output light per channel toward that white (all content, red keeps full white). `night-from`/`night-to` (both or neither; `HH:MM` local time, `sunrise` or `sunset`) bound the night, else it is always on. Sun times need `latitude` and `longitude` (degrees, north and east positive). `night-fade` (default `30m`) is how long a schedule switch takes (smooth, linear in kelvin, steps of 25 K). Startup and config reload apply immediately; a missing or unreadable zone falls back to UTC.  Affects HDR windows too (their vector kernels stay only for unshifted passthrough). Tests: `WM_TEST_CLOCK=<unix seconds>` starts the schedule clock, `WM_TEST_TIME_SCALE` speeds schedule and fade.
- SDR output stage: brightness, night light and ICC convert damaged rows into a separate 8-bit frame. SDR captures read the untuned composition. Vividness stretches sRGB toward the ICC gamut and requires a profile on SDR. Brightness scales linear light (50% is 0.5^(1/2.2) of the code). Neutral tuning skips the stage. The stage keeps direct scanout and planes off.
- SDR KMS dry run plans `GAMMA_LUT` for per-channel tuning. Channel mixing from matrix ICC primaries or vividness uses a gamma 2.2 `DEGAMMA_LUT`, a signed S31.32 `CTM` with night-light gains, and a linear-input `GAMMA_LUT` for brightness and panel response, if the CRTC has all three properties and valid table sizes. Logs show matrix words, the degamma payload, table summaries and saved property values. Multidimensional profiles use the software stage. The planner uses no DRM master, blob creation or commit. Night light shows its on state.

## Calibration

`wm-calibrate` shows paper white (80–400 nits), peak clipping, then near-black steps. Left/Right adjust. Return advances and saves at the last step. Escape discards. On a surface with preferred BT.2020 PQ encoding, the client tags the patterns and encodes absolute luminance with PQ. SDR patterns show “preview, needs HDR output”.

Save updates `reference-white`, `peak` and `min` in the config’s `output` block. Use `--config FILE` to select a config or `--dry-run` to print the block.

## Performance rules

See [performance](performance.md#architecture).

## Linux DMA-BUF

`zwp_linux_dmabuf_v1` v4 default and surface feedback advertise LINEAR XR24, AR24, XR30 and AR30, plus LINEAR Y'CbCr NV12, P010, YUYV and YU12. Y'CbCr buffers must be even-sized; every such buffer is accepted, upright or inverted, system or GPU memory, planes in one dma-buf or one per plane. With a Vulkan copy device the feedback also lists tiled Y'CbCr modifiers the device imports. The main and tranche device use the render node device number, or zero without a render node. Each client may hold 256 imported plane descriptors.
The software renderer waits for the writer’s sync_file on epoll and brackets mapped udmabuf reads with DMA_BUF_IOCTL_SYNC. Other exporters open the Vulkan copier on first use. Feedback then includes supported transfer-source modifiers in the render tranche. GPU copies transfer the full image and update damaged software pixels. An unchanged, undamaged reattach reuses the retained image. Copies wait on epoll and apply in surface commit order. Failed copies render opaque black and trace `dmabuf-copy-failed <surface>`. Release follows presentation of the replacing frame. Under `--renderer vulkan` the copier opens at startup, and an 8-bit GPU buffer no larger than the output, not inverted, is imported once per wl_buffer as a sampled image and drawn in place: no copy, the commit applies in order without waiting, the frame waits for the writer's sync_file on the GPU and becomes the buffer's implicit read fence. First import traces `dmabuf-gpu-texture <surface>`; a failed import traces `dmabuf-gpu-texture-failed <surface>` and that buffer keeps the copier. While a software frame composes, commits take the copier.

### Explicit sync

`wp_linux_drm_syncobj_manager_v1` v1 is advertised only when a render node (`/dev/dri/renderD*`, first in name order) supports timeline syncobjs. Errors per spec: `surface_exists`, `invalid_timeline` (fd not a syncobj), `no_surface`, `unsupported_buffer` (not a dma-buf), `no_buffer`, `no_acquire_point`, `no_release_point`, `conflicting_points` (same timeline object, acquire ≥ release). Points are double-buffered; a synchronized subsurface caches them with its buffer. While the syncobj object lives, buffers with points ignore implicit fences:
- Acquire point signaled: the commit applies as without a fence.
- Fence submitted, not signaled: a commit latched for a KMS plane passes it as `IN_FENCE_FD`; a GPU buffer Vulkan samples in place waits for it on the GPU; both apply at once. The fence is also added to the dma-buf's implicit fences, so a later copier import waits for it. Other commits wait for it on epoll.
- No fence submitted yet: the commit waits on epoll for the point to signal (syncobj eventfd), traced `syncobj-wait <surface>`; later commits queue behind it.
- Release point: signaled once wm no longer holds the buffer (not shown, queued, cached by a subsurface, read by a copy or retired by an unfinished frame), where `wl_buffer.release` would be sent; after the buffer's pending implicit read fences (a Vulkan frame) when there are any. A cached subsurface commit replaced before it applied signals its release point at once. `wl_buffer.release` is still sent.

## Color management

`wp_color_manager_v1` version 1 accepts named parametric descriptions with perceptual intent. Surface commits apply color state, including synchronized subsurface commits. Unset and XWayland surfaces use SDR sRGB. Preferred descriptions follow the output, initially SDR sRGB.

`output { icc = PATH }` reads an ICC v2/v4 RGB display profile at startup and on config reload. Paths expand `~`. Matrix/TRC profiles use the measured primaries and white balance. SDR also applies the per-channel response relative to gamma 2.2. HDR keeps the PQ transfer.

LUT profiles use the complete three-channel `B2A0` transform when present, or a numerical inverse of `A2B0`. Supported tags are `mft1`, `mft2`, `mAB` and `mBA` with XYZ or Lab PCS. The compositor precomputes a 17×17×17 RGB grid when the profile changes. Software interpolates the grid on damaged pixels, and Vulkan uploads the same grid for its output pass. SDR samples the grid after output tuning. HDR uses output peak as the grid's reference and removes the SDR primary ramps before encoding PQ. LUT profiles require composition. An unreadable or unsupported ICC file, or a display gamut narrower than sRGB, logs a rejection and leaves ICC correction off. Nested HDR software composition uses XR30 shared buffers when the host advertises them and accepts the PQ color description.

`wp_color_representation_manager_v1` tracks alpha, coefficients, range, and chroma location on surface commits, including synchronized subsurfaces.
Defaults are premultiplied-electrical, identity, full range, and unset chroma location. Coefficients and chroma location are `pixel_format` errors at commit on RGB buffers.
A Y'CbCr dma-buf is converted to electrical RGB with the committed matrix (BT.601, BT.709, BT.2020), range (full, limited) and chroma location (types 0-5; unset: type 0). Chroma is upsampled bilinearly at that location. Identity (unset) guesses limited-range BT.601 for buffers up to 719 rows and BT.709 above. 8-bit formats decode to XRGB8888, P010 to ten-bit XRGB2101010, so a surface color description applies as for packed 10-bit. Changing the representation redraws the whole surface at that commit, with or without a new buffer. System memory decodes on the CPU at import. The Vulkan renderer samples GPU memory in place through a sampler conversion (types 4–5 reconstruct chroma one luma row below the even sample, using a separate luma lookup). Otherwise the device copies the planes to host memory and the CPU decodes the copy; without a device the surface shows black. Opaque, upright NV12 and P010 with type 0 siting may take an overlay when its format, modifier, active COLOR_ENCODING and COLOR_RANGE match. Other Y'CbCr buffers compose.

## Screen sharing

- Capture ring: each live portal output, crop or toplevel share and each allowed ext-image-copy-capture toplevel session draws a four-physical-pixel inset ring on the display. The `rec` token colors bands of 2 px and 1 px around a 1 px `share-separator`. Square corners keep the window's focus outline outside the ring. The ring follows moves, resizes and workspace transitions, disappears when the source leaves view, and is hidden when paused, private, closed, stopped or locked. Captures read the scene beneath the ring, including screenshots and other concurrent streams.

Design: `docs/design/screenshare/README.md`. Decision: `docs/decisions/0004-screen-sharing.md`. Config: `screenshare` under Config.

- Processes: wm does all capture pixel work. wm spawns `wm-portal` before accepting clients, on a private `WAYLAND_SOCKET`; respawn backoff 1, 2, 4 … 30 s, reset when the portal sends `ready`. `wm-portal` owns `org.freedesktop.impl.portal.desktop.wm` (ScreenCast v6, Screenshot v3), PipeWire nodes, picker, consent dialog and grants.
- Protocols: private `wm_share_v1` (`libs/protocol/share-protocol/protocols/wm-share-v1.xml`), v4, portal connection only. Public `wm_share_launcher_v1` (`wm-share-launcher-v1.xml`): `ensure_portal` for `wm-portal --ensure`, grants nothing. Public direct capture: `ext_output_image_capture_source_manager_v1` and `ext_foreign_toplevel_image_capture_source_manager_v1`, `ext_image_copy_capture_manager_v1` with cursor sessions (shm, linux-dmabuf; damage, presentation time), `ext_foreign_toplevel_list_v1`, `zwlr_screencopy_manager_v1` v3. ext and wlr track damage per client buffer.
- Portal overlays use the fractional scale and viewport when both protocols are available. Otherwise they use the surface's `preferred_buffer_scale` as the integer buffer scale.
- The picker lists each output by name with its own live thumbnail and lists windows from every workspace. The selected output supplies the physical source size for the stream's `stream-size` setting.
- wlr-screencopy: `capture_output`, `capture_output_region` (clipped to the output; empty: `failed`), shm and linux-dmabuf buffers (size and format must match the `buffer`/`linux_dmabuf` events, else protocol error `invalid_buffer`). `copy` fills the whole region at once, no `damage` event; `copy_with_damage` waits for damage on that buffer, then sends `damage` in buffer coordinates. Frames of one manager overlapping in time use separate sessions. `overlay_cursor` is accepted and ignored until cursor capture lands.
- Sources: output; toplevel (its surface tree rendered off screen: covered and other-workspace windows stay live, no other window appears; size = toplevel buffer, direct sessions re-advertise buffer constraints on resize and stop with `source-gone` on unmap, portal resize-mode sessions re-advertise constraints on resize and portal sessions enter `source_gone` on unmap; popups only while the window is shown); region (logical px, output-local, picker minimum 64x64, optionally pinned to a toplevel); ultrawide `center` (16:9 at full height), `left`, `right` half; switchable (always fit, retarget keeps size); thumbnail (picker only, ≤ 320x200, 2-4 fps); still (Screenshot, Print, PickColor; one frame). Thumbnail and still: no ring, no LIVE entry, no trace. Retarget works on any portal session and switches it to fit at the kept size.
- Screenshots: Print and an interactive Screenshot call open the picker in screenshot mode; the choice is captured as one still, encoded as PNG (opaque: RGB) and saved as `<XDG pictures>/Screenshots/Screenshot from YYYY-MM-DD HH-MM-SS.png` (local time; ` (n)` suffix on collision). A call answers `uri` (`file://`, response 1 on cancel or Request.Close, 2 on failure); Print logs one stderr line. Non-interactive calls skip the picker and capture the first output. `target` option narrows the picker tabs. Print also makes the PNG the clipboard selection (`image/png`, ext-data-control, until another client copies). A Screenshot call does so only with the boolean option `clipboard` (wm extension, default false). PickColor: the picker opens a transparent overlay on one output; wm captures that output as one still (SDR sRGB, HDR tone-mapped) before any loupe shows, so the overlay never appears in it. A magnifier loupe (11x11 pixels, hex readout) follows the cursor; click answers `color` as `(ddd)` in 0.0-1.0 (response 0), Esc or Request.Close answers 1, failure 2.
- GlobalShortcuts (`org.freedesktop.impl.portal.GlobalShortcuts` v1): CreateSession, BindShortcuts, ListShortcuts, Session.Close; signals Activated and Deactivated. BindShortcuts opens an approval dialog (overlay like the consent dialog) listing the app id and each shortcut with its description and proposed trigger: the app's `preferred_trigger` (modifiers CTRL ALT SHIFT NUM LOGO plus an XKB key name, joined by `+`), shown as `trigger_description` (`Ctrl+Alt+A`). Search by description or shortcut id with Ctrl+F or the search button. Scroll the visible rows with the wheel or arrow keys. Rows start focused; Enter or a click on a trigger captures the next key press as the new trigger (keys wm's combo parser knows; Escape gives up; Delete clears; wm key binds never reach the dialog), Tab reaches Deny and Allow, `R` or a click toggles Remember (default on), Escape or Deny answers response 1 and wm drops the proposed triggers. Triggers are bound in wm before the dialog opens, tentatively and silent: a refused trigger (see below) shows "Taken by wm or another app"; Allow with a changed, refused trigger reopens the dialog. Remember writes each bound trigger per app id and shortcut id to `$XDG_STATE_HOME/stilra/share-shortcuts`; an app whose shortcuts all have a remembered trigger skips the dialog and gets them restored instead of its preference. Without Remember the stored trigger is forgotten. `NUM` means Num Lock on: KMS reads and tracks the evdev Num Lock LED. The active VT provides a fallback when the device LED cannot be read or set. Nested and virtual keyboards report Num Lock through the locked Mod2 modifier. A `NUM` trigger fires only while Num Lock is on; triggers without `NUM` ignore it. Manage entry `org.stilra.PortalShortcuts` on the portal object (any peer of the session bus): `List()` returns an array of (app id, shortcut id, description, trigger) for live and remembered shortcuts. `Manage(app_id)` opens the shortcut dialog for that app, including entries saved by apps that have exited. Edit a trigger by clicking it or pressing Enter, and remove it with Delete or Remove. Save applies edits and Cancel discards them. `Revoke(app_id, shortcut_id)` forgets the trigger, `SetTrigger(app_id, shortcut_id, trigger)` remembers a new one (error `InvalidArgs` when it does not parse; wm refusing it keeps the old trigger); each live shortcut that changes sends `ShortcutsChanged(session, shortcuts)`; a revoked shortcut stays listed with empty `trigger_description`. wm rejects triggers it cannot parse, that a wm key bind owns (wm wins) or that another portal shortcut holds; rejected shortcuts are omitted from the BindShortcuts answer. A shortcut without trigger is listed with empty `trigger_description`. wm sends the press and the release of a bound combo (the release even after modifiers changed); the portal turns them into Activated and Deactivated. A focused shortcuts inhibitor disables them like wm key binds. Without wm or with a wm lacking `wm_share_v1` v2 nothing with a trigger binds. A closed session, a lost portal connection or a new frontend owner drops its shortcuts.
- Buffers: wm allocates each session's ring once at the source's maximum size; never per frame. Content below the maximum: VideoCrop, no realloc. MemFd for every consumer; DmaBuf only per `share-dmabuf`. A slot is reused only when no consumer read is pending on it; busy: skip, never block.
- Frames: an armed slot with damage is filled at once from the current composed frame, else after the next compose that damages the source (or moves the embedded cursor). The portal paces by arming no faster than min(`max-fps`, consumer maxFramerate, output refresh), with a one-shot timer only while throttling; wm adds no timers. Damage accumulates per slot. ≤ 16 damage rects per frame, more: one bounding box. Full damage after start (PipeWire Start: `refresh`), new pool, retarget or state change. Static content: 0 frames, 0 wakeups in wm and portal. No session: no per-frame work beyond one empty-list check.
- Copies: output captures and streams copy on a worker thread after compose; `ready` follows when the copy lands. A compose during a copy stops it and the newest frame is copied next, to the end. A client shrinking its shm pool under a copy stops its session (`error`).
- Screenshots and SDR streams use untuned BGRx with tone-mapped HDR surfaces. For a readable HDR output with no active exclusions, a portal output stream with cursor hidden or sent as metadata also offers MemFd XRGB2101010 with full-range BT.2020 RGB and ST 2084 PQ. A worker copies the tuned PQ output into the chosen slots. Reduced slots use nearest sampling. If PQ becomes unavailable, the stream offers SDR and masks the old PQ slot content. wlr-screencopy (v3) and ext-image-copy-capture offer the same two pixel formats on a readable HDR output, with cursor-free PQ copied on the main thread (flows `capture-hdr*`). Active SDR output or region captures can force the HDR surface tone-mapped fallback. Active output captures keep direct scanout off.
- Cursor: the app's `cursor_mode` is honored: hidden, embedded or metadata (wm offers all three; `AvailableCursorModes` = 7). Picker offers "Hide cursor" only. Embedded streams draw the pointer image (as for direct captures) over the slot pixels with hotspot and sprite dimensions scaled into the slot, only while the hotspot is over the source area (window and region sources: over that window or region); pointer-only motion or a new image fills a slot with damage = old + new sprite rectangles. Metadata streams carry no sprite in the pixels: wm sends `cursor_image` when the image changes (at most 256x256, larger images count as hidden) and `cursor` (position relative to the crop, serial 0 hidden), at most once per loop pass and only on change. The portal writes `SPA_META_Cursor` (position, hotspot; bitmap only when the image changed, repeated until a frame carrying it was published) into every frame; a position change with static video publishes a cursor-only buffer (chunk size 0, no damage) paced to the rate cap, never resent by keepalive, using a reserved PipeWire buffer that wm never arms for video. If that buffer is held by the consumer, the next video frame can carry the update. Paused, private and closed states show no cursor.
- Embedded cursor (`paint_cursors` for direct clients): the pointer image (theme shape or client cursor surface, premultiplied alpha blended) is drawn over the copied frame at pointer minus hotspot, never into the on-screen frame. Pointer-only motion or a new image delivers a cursor-only frame: damage = old + new sprite rectangles, at most one per loop pass and capture request. Cursor sessions send `enter`, `hotspot` (again when it changes) and `position` (coalesced per loop pass) and deliver the image as ARGB8888 at its size; a size change sends new buffer constraints and a frame of the old size fails `buffer_constraints`; a cursor session alone keeps direct scanout. Toplevel sources: sprite and cursor-session position relative to the window's buffer, only while the window is on screen with the hotspot over it (else `leave`). `deny` clients: cursor sessions send no events, their capture sessions stop; `ask`: no events until one of the client's sessions is allowed, capture sessions join the consent dialog.
- States: pause (per session) and private mode (every session, portal and direct; `share private`) stream one card frame and keep sessions. A shared toplevel closing or its output being removed streams the closed card; the session waits for Switch source or Stop (a returning output resumes it). Precedence: private, closed, paused. `share stop` ends every session.
- Exclusions: apply to every capture path, including thumbnails and screenshots. Topmost excluded surfaces are removed (pixels underneath restored); covered ones are masked or blurred. An excluded surface (or one whose toplevel or layer surface matches) is topmost when no other non-excluded surface overlaps it; damage under it is never culled. Mask: solid desktop background colour over the parts no opaque surface covers. Blur: mean of 16 px blocks on an output-fixed grid; a blurred piece overlapping removed content is masked instead. Any change in what is excluded damages old and new rectangles. Toplevel source whose toplevel matches a rule: the whole image masked (or blurred), from the next frame. Never captured: wm overlays, portal surfaces (picker, region overlay, consent dialog), the panel LIVE popover.
- Panel protocol v3: `urgent` event after the `window` event of a window that asked for attention without focus (xdg-activation with an invalid token, X11 `UrgencyHint`); cleared on focus.
- Panel: LIVE chip visible while any session exists (portal or direct), not hideable; every session and every extra PipeWire viewer listed in the popover. Data over `wm_panel_v1` (panel spec); the portal reports viewers, transport and grants to wm over `wm_share_v1`, and wm relays panel Stop viewer, Switch source and Revoke back. Panel protocol v2: `capture_reset`, `capture_session`, `capture_viewer`, `capture_done` batches on every change (a batch with no session hides the chip); `grant` and `grant_removed` mirror saved permissions; requests `stop_capture`, `stop_all_captures`, `stop_viewer`, `revoke_grant`. The popover has a Sessions page (Stop all, Stop per session and Other viewer, footer "Saved permissions · n") and a Saved page (Back, Revoke per grant); Pause, Switch source, details, undo snackbar and the hidden-from-streams section are not built yet. Chip tokens `rec` and `on-rec`.
- Portal access: impl.portal calls only from the current owner of `org.freedesktop.portal.Desktop`; others get `org.freedesktop.DBus.Error.AccessDenied`. Start replies after core BoundProps for the node (global id, `object.serial`). Start always returns `persist_mode` = min(requested, user choice), 0 when Remember is hidden; `restore_data` only when `persist_mode` > 0.
- Direct clients: identity is the executable from `SO_PEERCRED` (`/proc/<pid>/exe`); toplevel app id shown only. Usability gate, not a sandbox. `deny`: session stopped, `ext_foreign_toplevel_list_v1` not advertised. `ask`: session inactive, list empty until allowed, consent dialog (Deny focused, Allow arms after 500 ms, never autofocused while typing). One dialog per client at a time: its other sessions and lists wait on it. Answers: once (the waiting sessions), session (until the client disconnects), always (exe path appended to `$XDG_STATE_HOME/wm/share-direct`, one per line, mode 0600), deny (`stopped`; the connection's later sessions stop at creation, no second dialog). A client that disconnects while asked cancels its dialog. No portal ready, or portal lost while asking: deny. Excluded toplevels are never listed. At most 16 direct sessions live at once; more are stopped at creation.
- Config load and reload set `screenshare.direct` and the `share-direct` rules. `WM_TEST_SHARE_DIRECT=ask|allow|deny` is a test override: it replaces `direct` only while the config omits it (flows set `allow`).
- Product timeouts (respawn backoff, Allow arming, toasts, keepalive) follow `WM_TEST_TIME_SCALE`; `wm-portal` reads the inherited variable at startup.

### Restore data

- Format: `("wm", 2, v)`, `v` is `a{sv}`:
  - `grant` `s`, required: 32 lowercase hex digits (128 random bits).
  - `label` `s`, optional: source name for the restored toast before the grant is read.
  - Other keys ignored.
- The source always comes from the grant entry, never from the blob.
- Restore (no picker, restored toast) only when SelectSources carries restore_data, vendor is `wm`, version is 2, `grant` is well formed, and a live entry with that id has the same app key. Anything else: picker.
- App key: frontend app id only (scope or Flatpak). Empty: Remember hidden, persist_mode 0, restore_data ignored.
- persist_mode 1: entry in portal memory only; portal restart forgets it. persist_mode 2: entry also in the grants file. The frontend owns tokens and app lifetime.
- Grants file `$XDG_STATE_HOME/stilra/share-grants`, mode 0600, replaced atomically (temp file + rename). First line `wm-share-grants 1`; other header, unreadable or not UTF-8: file ignored and never overwritten (fail closed). Save failed, or source not representable (`:` in a name): persist_mode 0. A new grant replaces any grant with the same app key and source/options. Then one grant per line, tab-separated: `<id>`, `<app key>`, `<source>`, `<options>`, `<last used, unix s>`. Tab, newline and backslash in fields escape as `\t`, `\n`, `\\`. Malformed lines are skipped.
  - `<source>`: `output:<name>`, `region:<output>:<x>,<y>,<w>,<h>[:pin=<app id>]`, `ultrawide:<output>:center|left|right`, `toplevel:<app id>:<title glob>` (restores the match with the highest picker `focus_serial`; none: picker).
  - `<options>`: comma list of `cursor=hidden|embedded|metadata`, `resize=fit|resize`, `size=native|half|1080p|<w>x<h>`, `fps=<n>`, `switch=yes` (restore as switchable); missing: config default.
- Revoke and Forget (portal toast or panel via `revoke_grant`) delete the entry, then PermissionStore: `List("screencast")`, `Lookup` each id, and `DeletePermission("screencast", id, <app key>)` where the data is `(suv)` with vendor `wm` and `grant` equal to the id. Old tokens then fall back to the picker.
- The portal remembers the last successfully started source per nonempty app key until it restarts. When the picker opens, it preselects that source if available and allowed by the request. The user still confirms the selection.

## Scale

- `output { scale = 1 | 1.25 | 1.5 | 2 | ... }`: multiple of 1/120 from 0.5 to 4; other values are errors. Default is the host scale when nested, or 1 otherwise; scale 1 changes nothing. `output NAME { scale }` wins for that output.
- Each surface uses the scale of the output its window overlaps most (no overlap: its workspace's output; layer surfaces: their output; subsurfaces and popups: their root). Its buffers are placed, its configure sizes sent and its border drawn at that scale; moving onto an output with another scale resends the preferred scale, rebuilds the resampled image and reconfigures.
- Logical units (physical / scale): gaps, configure sizes, popups and positioners, subsurface offsets, layer shell (sizes, margins, exclusive zone), Wayland pointer coordinates. Physical pixels: tiling, buffers, render, damage, capture, frame dumps; window borders are 2 logical px (`scale/border.rs`). Conversions live in one module (`scale.rs`): positions and rect edges `round(v * scale)`, sizes `round(size * scale)`, physical to logical `round(v / scale)` (output size too).
- `wl_output.scale`: ceil(scale). `wl_output.mode`: physical size. `zxdg_output_manager_v1` v3: each output’s logical position and size, then `wl_output.done`.
- `wl_surface.set_buffer_scale` (≥ 1, else `invalid_scale`) and `set_buffer_transform` (else `invalid_transform`) apply on commit. Surface size: buffer size, rotated by the transform, divided by the buffer scale; a viewport overrides it.
- `wp_viewporter`: `set_source` crops (wl_fixed rect in surface-scaled buffer coordinates; all -1 unsets; other negatives `bad_value`); `set_destination` sets the surface size (-1,-1 unsets; other non-positive `bad_value`). Source without destination: size = source size, `bad_size` if not whole. Source outside the buffer at commit: `out_of_buffer`. Requests after the surface died: `no_surface`. Second viewport per surface: `viewport_exists`.
- `wp_fractional_scale_manager_v1`: `preferred_scale` = surface scale × 120 on creation and on change. Second object per surface: `fractional_scale_exists`. `wl_compositor` v6: `wl_surface.preferred_buffer_scale` = ceil(surface scale) on creation and on change; `wl_surface.offset` and attach offsets are ignored.
- Drawing: a surface fills its logical rect × scale. If the (cropped) buffer has exactly that physical size and no transform, pixels copy 1:1 (fractional client with viewport, integer client with buffer scale = scale, scale 1). Else the compositor scales: bilinear on Vulkan, the software resample kernels on software. Direct scanout and direct present take only 1:1 buffers covering the output, so a fullscreen game at native size keeps them.
- Own clients (`panel`, `wm-wallpaper`, `wm-portal` picker, region, loupe and consent overlays) render at the exact scale: `stilra-wlclient` binds `wp_fractional_scale_manager_v1` and `wp_viewporter` when offered, draws buffers of `round(logical * preferred_scale / 120)` per axis (`stilra-scale`: same rounding as the compositor) and sets the viewport destination to the logical size. A preferred-scale change repaints the surface. Without either protocol: integer buffer scale (`ceil`, from `wl_output.scale` where the app tracks outputs; the portal overlays stay at 1). Layout, hit testing, damage, regions and pointer coordinates stay logical; `stilra-ui` paints at the scale (fonts `round(px * scale)`, icons looked up at the scaled size, line and ring widths, edges rounded so touching rects touch).
- `wm-calibrate` draws its fullscreen patterns into physical-sized buffers at the preferred scale and uses a viewport to keep the surface at its configured logical size. Scale changes repaint the current pattern.
- XWayland uses one scale across the packed canvas. In `native` mode (default), it sees each output at scale 1 in canvas pixels. The X root, window geometry, configure events and pointer coordinates use those pixels, and buffers draw 1:1. In `upscale` mode, the compositor divides the canvas by the primary output's scale for X coordinates and scales X buffers by that same factor. Output focus does not change it. Reload applies the mode live.
- The XWayland manager owns `_XSETTINGS_S0`. In native mode it publishes `Xft/DPI` at 96 × the primary output scale in 1/1024 DPI units, `Gdk/WindowScalingFactor` at that scale rounded down (minimum 1), and `Gdk/UnscaledDPI` at DPI divided by that factor. `Gtk/CursorThemeName` uses `XCURSOR_THEME` (default `default`) and `Gtk/CursorThemeSize` uses `XCURSOR_SIZE` (default 24) × the same scale, rounded to the nearest pixel. In upscale mode the settings use scale 1. Root `RESOURCE_MANAGER` also carries `Xft.dpi`, `Xcursor.theme` and `Xcursor.size`. The manager republishes when the settings scale changes. X cursor surfaces use the X root coordinate conversion.
- Cursor: theme shapes load at `XCURSOR_SIZE` × scale of the output under the pointer, the arrow scales with it; hotspots scale too. Client cursor surfaces scale by output scale / buffer scale.
- Reload with a changed scale or position: every `wl_output` resends geometry, scale, mode and `done`; xdg-output resends logical position and size; surfaces whose scale changed get `preferred_scale`, are reconfigured at their new logical size and have resampled images rebuilt from the last buffer.

## Outputs

- `--outputs N` (headless or nested, 1–8): N outputs `WM-1`..`WM-N`, each initially `--size`, side by side in the logical space (x = right edge of the outputs before it, y 0) unless `output NAME { position = X,Y }` places it. One `wl_output` global per output (name, logical position in `geometry`, physical mode); xdg-output reports each logical position and size.
- Canvas: outputs pack left to right into one frame (physical pixels); window rectangles and damage use displayed canvas coordinates.
- `output NAME { transform = normal|90|180|270|flipped|flipped-90|flipped-180|flipped-270 }` sets the panel orientation. Quarter turns swap the logical axes. `wl_output` reports the native mode and configured transform, and xdg-output reports the displayed logical size. Software and Vulkan compose in displayed orientation. Headless dumps pack native output pixels left to right. Nested host windows receive displayed pixels and use displayed axes for geometry and pointer input.
- Each output shows one workspace; output `i` starts on workspace `i + 1`. `Mod+N`: workspace shown on another output focuses that output, else it replaces the focused output's workspace. New windows open on the focused output.
- Each output has one ext-workspace group. Its visible workspace is active. Hidden workspaces stay in their last group, or the primary group until first shown. Removing an output moves its workspaces to the primary group.
- Directional focus or swap past the last window in that direction moves focus, or the window, to the neighbour output (nearest whose center lies that way); the window follows into the first tiled slot.
- The pointer focuses the output it moves onto (not while buttons are held, during drags, popup grabs or an exclusive layer surface). A floating window dropped with its center on another output joins that output's workspace.
- Pointer: logical position; motion deltas (KMS, relative virtual pointer, relative-pointer events) are logical units of the output under the pointer. It moves inside the union of output rectangles: crosses where outputs touch, slides along edges where they do not. Absolute virtual pointer extent spans the logical bounding box of all outputs. X11 root coordinates follow the XWayland scaling mode.
- Native pointer motion and touch coordinates follow the transform of their output. Virtual pointer coordinates and deltas use displayed logical axes.
- Fullscreen fills the window's output. Layer surfaces sit on their requested output (null: focused output) and reserve its usable area; their first configure is sized for that output.
- Subsurfaces inherit their parent's layer stack for painting and pointer hit testing.
- `wl_surface.enter`/`leave`: a mapped surface is on every output its rectangle overlaps; hidden or unmapped, on none. A `wl_output` bound later gets `enter` for surfaces already on it. Foreign toplevel `output_enter`/`output_leave` follow the same outputs.
- Companions: panel and wallpaper create one layer surface per `wl_output` and follow global add/remove.
- `output NAME { enabled = yes|no, scale, position = X,Y, mode = WxH[@Hz], hdr = yes|no, vrr = off|on|auto, transform }`: one output; unknown keys are errors. Named HDR switches override `--hdr` on headless and nested outputs with HDR support. HDR conversion covers HDR output rectangles; SDR outputs keep SDR color. Mixed headless dumps use a ten-bit PPM range, with SDR codes scaled to that range.
- `output NAME { enabled = no }`: output off. Its workspaces stay with their windows, hidden, reachable with `Mod+N`; its layer surfaces move to the primary output. Re-enabled, it shows the lowest workspace no output shows. One output always stays.
- Damage is clipped to each output. Frame callbacks and presentation use the output with the largest surface overlap. Headless outputs share a refresh grid. Nested multi-output opens one resizable host window per output, uses software buffers, and paces each window on its own host frame callbacks. It sends XR30 to hosts that support XR30 shared buffers and BT.2020/PQ descriptions.
- KMS snapshots can supply a `connectors` file with one line per connected connector: `NAME CRTC_MASK MODE [MODE ...]`. The mask uses hexadecimal CRTC index bits, and modes use `WxH@Hz` in preference order. The planner assigns compatible CRTCs and uses each named mode and logical position.
- KMS rotation is planned only in `--dry-run`. The plan uses primary-plane rotation when supported and composition otherwise. A saved `properties` file can describe the plane bitmask with `rotation ID CURRENT rotate-0=0 rotate-90=1 rotate-180=2 rotate-270=3 reflect-x=4`.
- Output capture selects the named output (portal) or the requested `wl_output` (wlr-screencopy and ext-image-capture). Regions use output-local logical coordinates and are converted at that output's scale. Captures read the composed canvas crop in the output's displayed orientation and report only damage inside that crop, in buffer coordinates. Direct sessions stop if the selected output is removed or its canvas rectangle changes.
- Portal streams and thumbnails use displayed orientation too. Picker topology reports the native output transform, and ext-image-copy-capture reports `normal` for the upright pixels it delivers.

## Tearing control

`wp_tearing_control_v1` defaults to vsync. A hint change or control destruction (reset to vsync) takes effect on surface commit. With `allow-tearing = on`, only the fullscreen surface supplying a direct frame can request an async flip. Headless and nested trace the chosen policy. KMS uses synchronized modesets and retries a rejected async page flip synchronously. A successful retry disables async for that output session.

## Cursor shape

`wp_cursor_shape_manager_v1` v2. `set_shape` from the client owning the surface under the pointer changes the cursor; from other clients it is ignored. Unknown shape values: protocol error `invalid_shape`. `default` is the built-in arrow (10x20, hotspot at the tip). Other shapes load from the Xcursor theme on first use: theme `XCURSOR_THEME` (default `default`), size nearest `XCURSOR_SIZE` (default 24), search path `XCURSOR_PATH` or `$XDG_DATA_HOME/icons`, `~/.icons`, `$XDG_DATA_DIRS/icons`, `/usr/share/pixmaps`; `Inherits=` followed up to 8 deep. File name: the CSS name, then legacy X11 names. Missing shape: arrow. Images cached per shape (misses too), no startup IO. Pointer leaving a surface, or its surface dying, resets to `default`. KMS shows the image on the cursor plane (switching buffers on change) or blends it in software; 10-bit outputs keep the arrow. Nested forwards the shape to the host's `wp_cursor_shape_v1`. Capture embeds the shown image, hotspot included. Trace: `cursor-shape <name> size=<w>x<h> hotspot=<x>,<y>` per change.

`wl_pointer.set_cursor` from the client under the pointer shows that surface as the cursor (`handlers/seat/cursor_surface.rs`): shm buffers and dma-bufs (AR24, XR24) up to 512x512, buffer scale honored, hotspot in surface units. A role-less surface keeps the pixels of its last supported buffer, so the request may come before or after the commit; a later commit of the shown surface updates the pointer (software, nested overlay and KMS cursor plane read the same image and generation; plane buffers have the device cursor size, `DRM_CAP_CURSOR_WIDTH` x `DRM_CAP_CURSOR_HEIGHT`, 64x64 without the capability; an image larger than that leaves the plane for the software cursor until a smaller one shows; headless `--planes` keeps the same rule against the cursor plane size). The KMS sprite origin is the current pointer position minus the shown image’s hotspot, including when a smaller image returns to the plane or the default arrow replaces a client cursor. Null surface: the cursor is hidden. The next `set_shape`, the pointer leaving the surface or the client's surface dying resets to the theme. GPU-only dma-bufs use the asynchronous Vulkan copier before the cursor commit applies. Unreadable buffers, 10-bit and other formats are not shown. Capture embeds the image. Trace: `cursor-surface size=<w>x<h> hotspot=<x>,<y> pixel=<argb hex>` (sprite in output pixels, pixel under the hotspot) per change.

## Input devices

Mice, touchpads and touchscreens (`libs/platform/input`, `input/input_devices/`) are decoded by wm from evdev records. Keyboards keep their own key path. Split motion, wheel and mouse-button nodes use the same pointer options as a mouse, including nodes shared with a keyboard. Absolute mice map their axis ranges to the output. High-resolution wheel events take precedence over legacy detents on the same axis in one report.

`input <pattern> { ... }` blocks set options for devices whose name matches (lowercase wildcard `*` at either end, no spaces; later blocks win). Keys: `accel = flat|adaptive`, `speed = -1..1`, `natural-scroll`, `tap`, `left-handed`, `disable-while-typing` (yes/no), `scroll-method = two-finger|edge|on-button-down|none`, `repeat-rate = 1..200`, `repeat-delay = 50..5000` (seat keyboard; last block setting them wins). Defaults: mice flat, no accel change, wheel only; touchpads adaptive, tap on, two-finger scroll, typing protection on. Changes apply live on reload, including `repeat_info` to bound keyboards. Left-handed swaps left and right buttons of that device. Relative pointer events report motion in logical units across output scales, including while locked or at an output edge. Decoders supply separate accelerated and pre-acceleration deltas. Absolute backends derive both deltas from consecutive positions.

Touchpad: a tap (touch under 200 ms, travel under 2 mm) clicks left, two fingers right, three middle. With `click-method = clickfinger` (default), a physical click picks the button by finger count. With `button-areas`, a contact in the bottom 12% on the right half gives a right click; other contacts give a left click. `thumb-detection = yes` ignores contacts starting in the bottom 12% for motion, gestures and taps, while keeping them eligible for button areas. `tap-drag = yes` presses the primary button when a finger returns within 200 ms of a primary tap and releases it on lift. With `drag-lock = yes`, lift keeps the button held so a new stroke can continue the drag. A stationary tap or physical click ends the lock. These three options default to no. Two fingers scroll (`axis_source finger`, `axis_stop` at the end), natural scroll inverts. `edge`: one finger starting in the right 12% scrolls vertically. Two fingers choose between scroll and pinch by whichever travels 2 mm first. Contacts starting in the outer 4% of the width, reported as palm (`MT_TOOL_PALM`), or starting within 500 ms of a key press are ignored. Motion is 15 px per mm, then flat or adaptive gain (adaptive: 0.8 + 0.25 per px/ms, up to 2.5).

`zwp_pointer_gestures_v1` v3 sends pinch (two fingers: scale, rotation), hold (three or four fingers resting) and swipe (three or four fingers, after 3 mm; a hold ends cancelled) to the client under the pointer. Horizontal three- and four-finger swipes preview the neighboring workspace with a live offset. Left selects the next workspace and right selects the previous one. Release commits after 80 logical pixels, or after 24 logical pixels at 0.6 px/ms or faster in the same direction with motion in the last 50 ms. Short or cancelled gestures snap back. If another output already shows the destination, a committed swipe focuses that output. Vertical swipes go to the client.

`gestures { ... }` accepts `swipe-3-left`, `swipe-3-right`, `swipe-4-left` and `swipe-4-right`. Each takes `workspace`, `client`, `none` or a keybinding action such as `layout next`. The first movement selects the action. Keybinding actions use the same release thresholds as workspace swipes. For unset entries, `workspace-swipe = no` forwards horizontal swipes to clients; otherwise they switch workspaces.

Touchscreen: `output = <connector-name>` in a matching input block maps the device to that output. The primary output is used when the mapping is absent or the connector is unavailable. A touch down focuses the hit window without moving the pointer. Each contact delivers `wl_touch` events to its initial surface, batched by evdev report. Device loss and dropped reports cancel affected sequences.

`zwp_tablet_manager_v2` v1 announces tablets, pens, erasers, airbrushes, mouse and lens tools, and pads. Tools use the same output mapping as touchscreens. Hover tracks the hit surface, with a grab during tip or button holds. The protocol delivers proximity, position, pressure when supported, tip and tool buttons per report. Pads expose one mode and send buttons, ring angles and strip positions to the client under the active tool. Rings use evdev `ABS_WHEEL` or `ABS_THROTTLE`, with negative values ending contact. Strips use `ABS_RX` or `ABS_RY`, with zero ending contact. Pad proximity loss or focus loss ends active ring and strip sequences.

Keyboard: `keyboard-layouts = us,de` enables the bundled US and German XKB groups in the given order. An optional `keyboard-keymap = <path>` supplies a compiled XKB v1 file, relative to the config file, with groups in the listed order. `Mod+Shift+Space` runs `keyboard-layout next`, wrapping to the first layout. The selected group goes to the focused client's `wl_keyboard.modifiers` and the input-method grab. Reload keeps the selection by name if present. `wm_panel_v1` v4 sends `keyboard_layout(index, name)` on bind and change. The index is zero-based and a null name means the seat uses its normal backend or virtual keyboard keymap. The v5 `keyboard_layout_switchable` event reports whether at least two layouts are configured. The rail shows the short name only in that case. Clicking sends `next_keyboard_layout`, which uses the same action as the shortcut. Trace: `keyboard-layout <index> <name>` or `keyboard-layout none`.

Flows drive fake devices: `WM_TEST_EVDEV=kind:name:fifo,...` (headless only; kinds `touchpad`, `touchscreen`, `mouse`, `keyboard`, `keyboard-mouse`, `tablet`, `tablet-pad`) reads `input_event` records from the FIFOs; no real device is opened.

## Input lock

For games and VMs. `zwp_keyboard_shortcuts_inhibit_manager_v1` v1: while the inhibiting surface has keyboard focus (`active` sent; `inactive` on focus loss), every key goes to it: no bindings, no `global-keys`/`exclusive-keys` routing. Second inhibitor on a surface: `already_inhibited`. `WM_TEST_NO_SHORTCUTS_INHIBIT` hides the global (tests). `zwp_pointer_constraints_v1` v1: a lock or confinement is active while the pointer is over its surface (`locked`/`confined`, `unlocked`/`unconfined`); oneshot ones end for good on deactivation. Locked: real motion leaves the pointer in place. Confined: clamped to the surface content. Regions and cursor hints are ignored. Second live constraint on a surface: `already_constrained`. `zwp_relative_pointer_manager_v1` v1: real motion sends accelerated and raw deltas to the relative pointers of the client under the pointer, including while locked. The deltas match when the input source supplies only one.

## Session lock

wm: `ext_session_lock_manager_v1` v1 (`handlers/session/session_lock.rs`). `lock` while no live lock client exists: the session is locked at once (`locked` sent), a second live client gets `finished`. While locked: every non-lock surface has no rectangle (not drawn, no hit test, no focus), keyboard focus is the lock surface (none without one), no binding, `global-keys`, portal shortcut, panel or portal action runs, keys are not forwarded to Xwayland, desktop animations end. Direct output captures show only the lock frame, while direct window captures and portal share streams are black. Pre-lock copies still in flight cannot publish after lock. Each output shows the background color until its lock surface maps. The lock client can request a lock surface for each newly added output. A second lock surface for the same output gets `duplicate_output`, and a role-bearing surface gets `role`. A lock client that crashes or breaks the protocol leaves the session locked; a new lock client takes over (relaunch). Only `unlock_and_destroy` from the owner unlocks; `destroy` while locked is `invalid_destroy`. Caps Lock toggles the locked Lock modifier for every client. Trace: `session-lock 1|0`, `lock-client 1|0` (live owner), `action`s are absent while locked.

Component `lock` (package `lock`, optional; absent binary: `Mod+L` shows the program-not-found notice):

Password text follows the compositor's XKB keymap and active group.

- `lock`: takes the lock, shows blurred wallpaper (`LOCK_WALLPAPER`, else the `wallpaper { path }` image or first file of its directory; solid dark fill without), clock, date, avatar (`~/.face`, AccountsService icon, else initial) and name (GECOS), inset password field shared with the greeter: one dot per character, Caps Lock hint below, danger ring plus shake after a wrong password. Enter checks, Backspace/Escape edit. Exit 0 after unlock. Stdout lines for supervisors: `locked`, `drawn` (first frame sent and acknowledged), `denied`.
- Auth without libpam: runs the setuid helper `unix_chkpwd <user> nonull` (first of `/run/wrappers/bin`, `/usr/bin`, `/usr/sbin`, `/sbin`, `/bin`), password plus NUL on stdin, exit 0 grants. Requirement: the helper installed setuid root (PAM packages ship it; NixOS: `security.wrappers.unix_chkpwd` or a PAM service). Missing helper: the field says so, the session stays locked. Test hooks: `LOCK_HELPER` (fake helper), `LOCK_USER`.
- Fingerprint verification through fprintd runs alongside the password field when the user's default reader is available. The lock claims the reader, starts verification for any enrolled finger, retries failed matches and releases the reader when it exits. An unavailable reader leaves password entry available.
- `lock --watch [--sleep on|off]`: wm starts this system-bus watcher as a companion. The user's logind `Session.Lock` signal starts `lock`. By default the watcher holds a logind `Inhibit("sleep", …, "delay")` file descriptor. On `PrepareForSleep(true)` it starts the lock and releases the descriptor after the client reports `drawn`. On `PrepareForSleep(false)` it reacquires the inhibitor. If the watcher cannot confirm the lock frame, logind's own delay timeout applies.

## Polkit agent

wm starts `stilra-polkit` when installed. The agent finds its logind session and registers with the system PolicyKit authority. Without an authority it exits quietly. Each challenge opens a scaled, keyboard-exclusive layer dialog. Concurrent challenges wait in arrival order. The account control selects among local users accepted by the authority, including primary and supplementary group members. The title’s info button reveals the action ID and supplied metadata. A single account appears as a caption. Multiple accounts open a picker. The dialog reserves space for nonstandard PAM prompts, messages and errors only when needed. Hidden answers show dots and echo-on answers show text.

Only the distribution helper verifies credentials. Failed authentication starts a fresh helper, up to three attempts per challenge. Escape, Cancel, authority cancellation and session teardown discard the answer and stop the helper. Closing the last dialog releases the surface. The idle agent waits on descriptors. A clean session shutdown unregisters the agent. See [Polkit setup and design](design/polkit/README.md).

## Greeter

The NixOS greetd session sends compositor and greeter diagnostics to the journal under `stilra-greeter`.

`wm --greeter /absolute/path/to/stilra-greeter` runs the login screen on a private inherited Wayland connection. It uses fixed compositor settings and disables the public socket, Xwayland, application shortcuts, desktop companions, user configuration, and idle actions. wm exits with the greeter and stops it on compositor teardown. The live greeter uses the compositor's logind-managed KMS backend.

`stilra-greeter` shows a mono clock and date above a row of circular account portraits directly on blurred wallpaper. The active portrait and name are larger and brighter at the center above the inset password field. Click a portrait or name, or press Left or Right, to move that account to the center and clear and refocus the password field. Wayland frame callbacks pace the slide and resize. The greeter reads `animations { }` enabled and speed settings from `/etc/stilra/config`, with defaults from `STILRA_DEFAULT_CONFIG`. It switches instantly when animations are disabled. The selected local account supplies a readable wallpaper from its Stilra config, with a theme gradient fallback.

The row shows up to five accounts at a time. Longer lists use the bottom-center Switch user control as a fallback, with pointer selection, arrow keys and Enter, and type-to-filter by username or display name. `STILRA_GREETER_USERS` restricts the listed accounts. Other user… accepts a manual username for greetd and is available from the bottom center or the fallback list, including with an empty list. The lower-left picker lists installed Wayland sessions and defaults to Stilra. After a successful start, the greeter remembers the account and per-account session IDs in its private `$XDG_STATE_HOME/stilra/greeter` file, using the greeter's home state directory when unset. It restores the last account if currently listed and the session if still installed. Power controls sit in the lower right and show their labels on keyboard focus. Sleep appears when authorized. Power actions use logind. The login screen reads `theme { }` from `/etc/stilra/config`. See [greeter design](design/greeter.md).

Focus starts in the password field. Tab and Shift+Tab traverse controls, Enter activates the focused control, and Escape clears the answer or cancels an empty authentication prompt. The greeter sends authentication and the selected session to greetd through `GREETD_SOCK`. It submits a pre-entered password to a conventional first password prompt and presents other secret and visible prompts, informational messages, and errors inline. Authentication errors return focus to the password field and use the danger token for the field border. After greetd accepts the session command, the greeter exits and greetd starts the authenticated session. The idle clock uses one deadline per minute.

## Input methods

`zwp_text_input_manager_v3` v1 (text fields, e.g. foot, GTK, Qt), `zwp_input_method_manager_v2` v1 (fcitx5, ibus-wayland) with `zwp_input_popup_surface_v2` and `zwp_input_method_keyboard_grab_v2`; `zwp_virtual_keyboard_manager_v1` carries the input method's own keys back.
- Text input focus follows keyboard focus: a client's text inputs get `enter` for its focused surface and one `leave` when focus moves away or before the surface is destroyed. A text input created while its client has focus gets `enter` at once if the focused surface and its role are still alive. `leave` disables the text input; the client enables it again after the next `enter`.
- `enable`, `disable`, surrounding text, change cause, content type and cursor rectangle apply on `commit`; `enable` resets pending state to protocol defaults. A text input without focus cannot enable.
- Enabled text input: the input method gets `activate`, `surrounding_text`, `text_change_cause`, `content_type`, `done`. Later commits send only the changed fields, then `done`. `disable` (committed), `leave`, destroy or client disconnect: `deactivate`, `done`. A second text input enabling takes over (`deactivate` then `activate`). An input method created while a text input is enabled gets its `activate` at once.
- One input method per seat: the second `get_input_method` gets `unavailable` and is ignored. After the first is destroyed or disconnects, a new one may bind.
- Input method `commit_string`, `set_preedit_string`, `delete_surrounding_text` apply on its `commit(serial)` and go to the active text input as `preedit_string`, `commit_string`, `delete_surrounding_text`, `done(serial)`. Absent parts are sent empty (clears a preedit). `serial` is the text input's `commit` count. A mismatched input-method serial is still relayed. Without an active text input the request is dropped.
- Popup surface: overlay-stack layer above windows and layer surfaces. Hidden unless the input method is active and the popup has a buffer. Placed at the active text input's cursor rectangle: below it, above when it does not fit below, x clamped into the output. `text_input_rectangle` gives the rectangle in popup-local coordinates on every placement change. Second role on a surface: protocol error.
- Keyboard grab: keymap and `repeat_info` on creation, then keys and modifiers go to the grab instead of the focused client. Compositor shortcuts run first. A release goes to the client when its press did. Keys from a virtual keyboard of the input method's client bypass the grab. A newer grab replaces the old one.
- No timers, polling or per-key allocation beyond generated event arrays.

## Activation

`xdg_activation_v1`. A token is valid when, at `commit`, the client has keyboard focus and set the focused surface, or set a serial among the last 64 input serials while it has keyboard or pointer focus. Every token gets a unique unguessable name; the last 32 are kept. `activate` with a valid token issued at most 10 s earlier (`WM_TEST_TIME_SCALE` divides) focuses the toplevel, switching workspace like a panel activation. Unknown, invalid, used or stale tokens mark the toplevel urgent instead; focus stays. Tokens are single use. Urgency ends when the window gets focus or unmaps; the panel does not show it yet. Processes wm starts (`terminal`, `launcher`, `spawn`, `start`) get a valid token in `XDG_ACTIVATION_TOKEN`; companions and the portal get no new token. Trace: `activation surface=<id> focus|urgent` per `activate` on a toplevel.

## Toplevel icons

`xdg_toplevel_icon_manager_v1` advertises sizes 32 and 64. `add_buffer` copies a square shm buffer (side 1–512, at most 8 per icon; else `invalid_buffer`) at once. `set_icon` stores the icon (theme name and images) for the toplevel, replacing any earlier one; null removes it. An icon used by `set_icon` is immutable (`immutable` error on change). Icons of gone toplevels are dropped. Not shown by the panel yet. Trace: `toplevel-icon surface=<id> name=<name|-> sizes=<list|->` per `set_icon`.

## Presentation feedback

Headless `--kms-fake clock` uses modeled KMS flip completion for both renderers. Vulkan composition must finish on its render fence before the modeled output can display that frame. Feedback, frame callbacks and release points follow the modeled flip.

`wp_presentation` v2 reports CLOCK_MONOTONIC time on the same readiness signal as frame callbacks. Headless software uses the frame tick and refresh period. Vulkan reports submitted feedback on render fence completion and paces completed callbacks on the refresh grid. Nested uses host frame completion with unknown refresh. KMS uses the DRM timestamp and vblank sequence, with zero refresh under VRR. Fixed refresh targets repaint 1 ms before the next predicted vblank when work is queued. VRR submits available work without the fixed-refresh deadline or an idle repaint timer. Headless and nested set ZERO_COPY on feedback for the surface supplying the direct frame. Synchronized KMS presentation sets VSYNC, and page flips also set HW_CLOCK and HW_COMPLETION. Replaced unsubmitted commits, hidden surfaces, and destroyed surfaces discard outstanding commit feedback. Disconnect drops the surface and its feedback.

- `wp_fifo_v1`: `set_barrier` records a barrier on application. The existing frame completion clears it. `wait_barrier` delays a subsequent commit while the visible surface's barrier is active. Synchronized subsurfaces ignore waits.
- `wp_commit_timer_v1`: `set_timestamp` gives the next commit an earliest presentation time on the same clock. A one-shot timer makes that commit eligible and the backend presents it on its ordinary frame schedule. Both timing protocols are available to sandboxed clients.
- A parent commit applies synchronized descendants' cached commits and subsurface placement in the same frame. The group waits for every member's timestamp and buffer readiness, and for applicable FIFO barriers.

Exception: surfaces in a captured toplevel's tree that are hidden (covered, other workspace) get frame callbacks and presented feedback at stream rate, timed by the capture frame that contains the commit; they are never sent `suspended`.

## Small protocols

- Core globals: `wl_compositor` v6, `wl_subcompositor` v1, `wl_shm` v1, `wl_seat` v5, `wl_data_device_manager` v3, `xdg_wm_base` v3, `wl_output` v4 per output, `zxdg_output_manager_v1` v3 and `zwlr_layer_shell_v1` v4.
- `wl_surface.set_input_region`: applies on commit in surface-local coordinates. An empty region passes input through, including on panel toasts. A null region restores the default hit area.
- `zwlr_virtual_pointer_manager_v1` is headless only. `xwayland_shell_v1` is visible only to the XWayland peer. `wp_fractional_scale_manager_v1` is suppressed by `WM_TEST_NO_FRACTIONAL_SCALE`. `wp_linux_drm_syncobj_manager_v1` requires a timeline-capable DRM device.

- `wp_drm_lease_device_v1`: restricted to ordinary clients in headless `--planes default --kms-fake default` sessions. Advertises the fake non-desktop connector `FAKE-VR-1`. Grant withdraws it, a competing request finishes without a lease, and destroying the lease or disconnecting restores the connector. Device and lease descriptors are fake eventfds. No hardware DRM path.
- `wl_data_device.start_drag`: the origin's button, key or touch-down serial starts a drag. A pointer or key drag follows the pointer. A touch drag follows its initiating contact. Releasing the initiating input drops the drag, and Escape cancels it. An optional drag icon follows the drag above all surfaces using its committed surface offset. It is excluded from hit testing and hidden when the drag ends.
- `xdg_popup.grab` accepts a button, key or touch-down serial delivered to its client. Touch outside the popup dismisses it.
- `xdg_toplevel_drag_v1`: an input drag can attach an existing or unmapped toplevel. On map the attached window floats and follows the drag at the requested offset. The window and its tree are skipped when finding drop targets. An accepted drop completes through the data offer, otherwise the attached window stays at the release position. Unmap detaches the window. Available to sandboxed clients.

- `zxdg_decoration_manager_v1`: wm draws every border, so each toplevel gets `server_side`, again after every `set_mode` and `unset_mode`. A second decoration object for one toplevel is `already_constructed`; destroying it allows a new one.
- `wp_single_pixel_buffer_manager_v1`: `create_u32_rgba_buffer` makes a 1x1 premultiplied Argb8888 `wl_buffer` (high byte of each channel). The buffer stores its color inline and needs no SHM allocation. It commits, releases and survives `wl_buffer.destroy` like any other buffer. A `wp_viewport` destination fills the surface with the color.
- `wp_alpha_modifier_v1`: `set_multiplier` (32-bit, applied on commit like the buffer; subsurfaces cache it) multiplies the surface's window opacity (rules and animation included) in every compose path, including factors below 1%. Destroying the object restores full opacity on the next commit. Second object for a surface: `already_constructed`. Applies to its own surface only, not subsurfaces.
- `wp_content_type_manager_v1`: `set_content_type` (`none`, `photo`, `video`, `game`; applied on commit, destroying the object resets to `none`; second object `already_constructed`). A fullscreen `game` surface without a `wp_tearing_control_v1` object may present with async flips (`allow-tearing = on`); a tearing-control object always decides alone. KMS accepts `vrr = off|on|auto` in `output` and named `output NAME` blocks, with `auto` as the default. The named setting overrides the unnamed setting, and `--vrr` overrides both. A compatible connector and CRTC are required. Auto enables VRR for fullscreen `game` content. The legacy `--vrr fullscreen` skips fullscreen `photo` and `video`; `--vrr always` aliases `on`. Trace: `content-type surface=<id> <kind>` per change.
- `xdg_wm_dialog_v1`: `set_modal` and `unset_modal` apply at once. A modal toplevel with a parent floats centered on it (as any child window) and, while mapped, blocks the parent window and its popups and subsurfaces: keyboard focus goes to the dialog (nested dialogs: the innermost), and the pointer passes over the blocked surfaces without enter, motion or buttons. Unset, unmap or destroy unblocks. A second dialog object for one toplevel is `already_used`.
- `wp_security_context_manager_v1`: `create_listener` with `commit` makes wm accept clients on the given listening socket until its close fd hangs up (`set_sandbox_engine`, `set_app_id`, `set_instance_id` once each before commit; later requests are `already_used` or `already_set`). Clients of that socket are sandboxed and never see: `zwlr_screencopy_manager_v1`, `ext_image_copy_capture_manager_v1` and both image capture source managers, `ext_data_control_manager_v1`, `zwlr_data_control_manager_v1`, `zwlr_virtual_pointer_manager_v1`, `zwp_virtual_keyboard_manager_v1`, `zwp_input_method_manager_v2`, `ext_workspace_manager_v1`, `ext_foreign_toplevel_list_v1`, `zwlr_foreign_toplevel_manager_v1`, `zwlr_layer_shell_v1`, `wm_panel_v1`, `wm_share_launcher_v1`, `ext_session_lock_manager_v1` and `wp_security_context_manager_v1` itself (no nesting). XWayland, portal and ordinary socket clients are unaffected. New globals acting on the whole session use `restricted!` in `handlers/mod.rs`. Trace: `security-context app=<id> engine=<name> instance=<id> listen|close`.
- `zxdg_exporter_v2` and `zxdg_importer_v2`: `export_toplevel` (toplevels only, else `invalid_surface`) returns an unguessable handle string; `import_toplevel` of a known handle gives an imported object, of an unknown or withdrawn one an inert object that gets `destroyed` at once. `set_parent_of` parents the child toplevel to the exported window exactly like `xdg_toplevel.set_parent` (the child floats centered on it; panel and foreign-toplevel parents follow). Destroying the imported object, the export, or the exported surface removes the parent; imports of a withdrawn export get `destroyed`.
- `xdg_toplevel_tag_manager_v1`: `set_toplevel_tag` stores the tag and re-resolves the window's rules at once (`app tag:<name>` blocks, see Config); the description is dropped.
- `xdg_system_bell_v1`: `ring` (with or without a surface) starts the configured `bell` command at most once per 100 ms. With `bell-flash = on`, a ring overlays the `theme.bell-flash` color for 100 ms on the surface's output or the focused output if the surface has no position. A locked session suppresses the flash. Trace: `bell surface=<id|->` per ring.

## Idle and power

Idle time counts from the last key, button, motion, scroll, gesture, touch or tablet action. One timerfd serves every deadline and is re-armed lazily: input only sets a flag (no clock read or syscall per event); the timer fires at its old deadline, re-checks the last input time and re-arms. A pass that saw input while a stage or notification had fired ends it (wake).

```
idle {
    dim = 4m                   # duration (ms s m h) or off
    lock = 5m                  # runs the `lock` program; a missing program is silent
    screen-off = 10m           # output power off
    suspend = off              # calls logind Suspend(false)
    on-battery = 100%          # 10% to 100%: multiplies every timeout on battery
    inhibit-fullscreen = no    # a visible fullscreen window inhibits idle
}
```

- Stages run in order dim, lock, screen-off, suspend; each runs once per idle period. Suspend requires a running lock watcher. Input ends the period: the veil clears, output power returns, `ext_idle_notification_v1` resumes. `WM_TEST_TIME_SCALE` divides every timeout; `WM_TEST_IDLE=off` turns the four stages off (flow harness default); `WM_TEST_ON_BATTERY=1|0` replaces the sysfs battery reading.
- Dim fades the display to 63% darkness over 600 ms. Screen-off blanks it at once. The veil is applied during presentation, with a Vulkan overlay on the GPU path, and forces composition while active. Captures contain the scene before the veil. KMS dry-run reports the selected output's CRTC `ACTIVE` transitions and restore value when that property is available. Running KMS still scans out the blank frame.
- `ext_idle_notifier_v1` v2: `get_idle_notification` idles only while no inhibitor is active; `get_input_idle_notification` ignores inhibitors. The timeout is in ms, 0 idles at once. After an inhibitor ends, respecting notifications count from that moment. A new inhibitor resumes respecting notifications.
- Inhibit: `zwp_idle_inhibitor_v1` counts while its surface is visible (current workspace, mapped). Built-in stages respect it too. `inhibit-fullscreen = yes` adds any visible fullscreen window.
- `zwlr_output_power_manager_v1`: changing a power object's mode affects its output and sends that output's current mode to its other power objects. New objects get the current mode. Idle screen-off blanks every output. Input wakes powered-off outputs.
- D-Bus `org.freedesktop.ScreenSaver` exposes `Inhibit` and `UnInhibit` on the session bus. Cookies belong to the calling peer and expire on disconnect. The portal Inhibit interface forwards the idle flag through `wm_share_v1` v3. Closing the request or disconnecting releases the inhibitor.
- Trace: `idle dim|lock|screen-off|suspend|resume`, `idle notify <ms> idled|resumed`, `output-power on|off`, `idle-spawn <pid>`.

## Trace contract

`wm --trace <file>` buffers events and writes them on exit: `<CLOCK_MONOTONIC ns> <event> <arg>` per line.

| Event | Arg | When |
| --- | --- | --- |
| `dmabuf` | `surface=<id> fmt=<fourcc> mod=<hex> exporter=<name> path=cpu\|gpu-needed` | surface imports a DMA-BUF |
| `activation` | `surface=<id> focus\|urgent` | `xdg_activation_v1.activate` on a toplevel |
| `cursor-shape` | `<name> size=<w>x<h> hotspot=<x>,<y>` | pointer cursor shape changes |
| `cursor-surface` | `size=<w>x<h> hotspot=<x>,<y> pixel=<argb hex>` | a client cursor surface became the pointer image (`set_cursor`, or a commit of that surface) |
| `pointer-cursor` | `shape\|surface\|hidden` | the client under the pointer asked for a cursor: `wp_cursor_shape_v1.set_shape`, or `wl_pointer.set_cursor` with or without surface; every request |
| `pointer-hint` | `<x> <y>` | `zwp_locked_pointer_v1.set_cursor_position_hint` (not used by the wm; traced for nested tests) |
| `flip` | `vsync\|async` | direct presentation policy changes or first frame |
| `security-context` | `app=<id> engine=<name> instance=<id> listen\|close` | sandbox listener started on commit, or stopped on close fd hangup |
| `bell` | `surface=<id\|->` | `xdg_system_bell_v1.ring` |
| `content-type` | `surface=<id> none\|photo\|video\|game` | `wp_content_type_v1` hint changes on commit |
| `idle` | `dim\|lock\|screen-off\|suspend\|resume`, `notify <ms> idled\|resumed` | idle stage ran, input or an inhibitor ended idle, a client notification changed state |
| `output-power` | `on\|off` | output power changed (stage, client request or wake) |
| `toplevel-icon` | `surface=<id> name=<name\|-> sizes=<list\|->` | `xdg_toplevel_icon_manager_v1.set_icon` on a toplevel |
| `planes` | `primary=scanout:<id>\|compose overlays=-\|<plane>:<id>,… cursor=plane\|compose\|hidden composed=<n>` | `--planes` plan changes; overlays topmost first |
| `kms` | `primary=client\|gpu\|composed <plane>#<id>:<PROP>=<value>,…` | `--kms-fake` request changes; `IN_FENCE_FD=fence\|-1` |
| `kms-gpu-targets` | `<FOURCC>:<MOD> <count>\|off: <reason>` | GPU scanout targets created, or refused for good |
| `dmabuf-import` | surface id | dma-buf pixels copied into surface pixels |
| `dmabuf-scanout-latch` | surface id | dma-buf commit latched for a KMS plane (primary or overlay), no CPU fence wait, no Vulkan copy |
| `syncobj-wait` | surface id | explicit sync commit queued until its acquire point (or its fence) signals on epoll |
| `dmabuf-lease-import` | surface id | GPU dma-buf left its plane; asynchronous Vulkan import into surface pixels started |
| `dmabuf-gpu-texture` | surface id | Vulkan renderer imports a client dma-buf for sampling in place |
| `gpu-device-lost` | frame seq | Vulkan renderer dropped after a lost device; software composes |
| `gpu-restored` | frame seq | Vulkan reopened after the retry delay |
| `kms-test` | `<assignment count>` | TEST_ONLY of a new plane layout |
| `kms-reject` | `<plane> <fourcc>:<modifier>` | import or TEST_ONLY refusal, blacklisted |
| `color-repr` | `surface=<id> alpha=<m> coeffs=<c> range=<r>` | commit changes effective color representation |
| `color` | `surface=<id> primaries=<p> tf=<tf> max=<nits>` | commit changes effective color description |
| `output-scale` | `<scale>@<logical w>x<h>` | primary output scale at startup, and each reload that changes a scale or position |
| `surface-scale` | `<surface id> <scale>` | a surface moved to another scale (output change or reload) |
| `output` | `<name> canvas <x>,<y> <w>x<h> logical <x>,<y> scale <scale>` | per output after the output set changed (`--outputs`, enable, disable) |
| `output-focus` | output name | pointer crossed onto another output, which takes keyboard focus |
| `output-move` | `<window id> <output name>` | floating window dropped on another output joined its workspace |
| `output-removed` / `output-added` | output name | output turned off / on (`output NAME { enabled }`) |
| `key_in` | `<evdev keycode>:<0\|1>` | key read from backend |
| `config` | `ok` or `error` | saved configuration applied or rejected |
| `pass` | window id | key forwarded to an unfocused keyboard |
| `action` | action name | dispatch finished (spawn: `exec` requested); also a workspace activate committed over `ext_workspace_manager_v1` (`workspace`) |
| `spawn` | child pid | child created |
| `autostart` | child pid | configured start command spawned |
| `session-lock` | `1\|0` | session locked, unlocked by the owner |
| `lock-client` | `1\|0` | a lock client took the lock, its connection ended |
| `x_map_request` | XID | WM received X11 MapRequest |
| `map` | window id | first buffer commit of a new toplevel |
| `animation` | `<kind>:<window id>:start\|end` | animation started or finished; kinds `open`, `close`, `retile`, `workspace`, `focus` |
| `focus` | surface id, or 0 for no focus | keyboard focus changed |
| `float` | window id:0 or 1 | returned to tiling or became floating |
| `tile-drop` | `<window id> <x> <y> <width> <height>` | interactive drop placed a tile in canvas pixels |
| `blur` | surface id | backdrop recomputed for the surface |
| `blur-tiles` | count | output-aligned 128 × 128 tiles built for that paint |
| `blur-quality` | cache row spacing | costly damage enables compact blur rows |
| `compose-ns`, `compose-idle-ns` | ns | measured headless composition with damage or idle, respectively (`WM_BENCH_COMPOSE=1`) |
| `blur-ns`, `blur-bytes` | ns, bytes | tile construction time and retained tile storage on measured rebuilds |
| `blur-prewarm-pending` | surface id | a software paint used the solid backdrop while a wallpaper build ran |
| `blur-prewarm-ns` | ns | snapshot and filter time for a published wallpaper batch |
| `frame` | frame seq | composed frame handed to backend |
| `callback-tick` | scheduled CLOCK_MONOTONIC ns | headless callback timer consumed |
| `present` | frame seq | host presentation/frame done or KMS flip completion |
| `presentation-presented` | surface id | a feedback object reports presentation |
| `presentation-discarded` | surface id | a feedback object reports discard |
| `capture-session` | `id=<n> src=output:<name>\|toplevel:<id>\|region:<x,y,w,h> via=portal\|direct` | session created (ultrawide traces as its region; switchable as its current source; thumbnail and still not traced) |
| `capture-format` | `id=<n> fmt=<fourcc> max=<w>x<h> mod=<hex>\|shm` | buffers pooled or renegotiated; `shm` for memfd and shm buffers, `<hex>` for dma-buf |
| `capture-frame` | `id=<n> seq=<seq> rects=<k> crop=<w>x<h> copy-ns=<main-thread ns> worker-ns=<ns>` | `ready` (or direct-protocol equivalent) sent |
| `capture-idle` | `id=<n>` | capture pending, no damage, nothing scheduled |
| `capture-skip` | `id=<n> reason=busy` | frame skipped: no free slot (rate caps are the portal's) |
| `capture-stop` | `id=<n> reason=client\|user\|denied\|source-gone\|version\|error` | session ended |
| `capture-consent` | `id=<n> exe=<path> answer=once\|session\|always\|deny` | consent answered (`id`: the direct session) |

KMS records `present_kernel_ns` immediately after `present`, with the DRM event timestamp in monotonic nanoseconds.

`wm-bench` injects via virtual keyboard and stamps sends with `stilra_sys::time::monotonic_ns()`.

| Metric | Span |
| --- | --- |
| Shortcut dispatch | `key_in` -> `action` |
| Focus, key to visible | send -> first `frame` after `focus` |
| Launch, key to first frame | send -> first `frame` after `map` |
| Launch: dispatch | `key_in` -> `spawn` |
| Launch: terminal startup | `spawn` -> `map` |
| Launch: composition | `map` -> `frame` |

Software timing proxies: exclude keyboard hardware, kernel input, scanout, panel response. Reports must say so.
