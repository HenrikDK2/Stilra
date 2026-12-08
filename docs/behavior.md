# Desktop behavior specification

Expected behavior and configuration for Stilra components.

## Behavior

- Each workspace tiles using its current layout.
- A new window gets focus. In the automatic centered layout it takes the next slot, keeping the master in the middle. Other layouts put new windows in slot 1. Closing a window focuses the next window.
- Every tiled and floating window has a full outline on all four sides of its committed window geometry, 2 logical px thick (`round(2 * scale)` physical, at least 1): `outline-active` when focused, `outline-inactive` otherwise (see Animations). A layer-shell overlay that takes keyboard focus, such as Seek, leaves the focused window activated (xdg `activated` state and `outline-active`) until another window takes focus. Fullscreen windows have none.
- The outline surrounds the committed window geometry. `xdg_surface.set_window_geometry` (size > 0 else `invalid_size`, clamped to the buffer) marks the window inside the buffer and clips CSD shadows. Without a geometry the whole buffer is the window. Floating outlines follow rounded corners when the compositor can infer them from the committed alpha pixels. Opaque buffers and buffers without CPU-readable alpha use rectangular outlines. Rounded XDG popups can receive a quiet outline outside their positioned geometry. Layout, hit testing, animations, snapshots and popup placement use the window geometry. Surface-local pointer and subsurface coordinates count from the buffer corner.
- Layout never waits for the client: a new window maps on its first buffer (configured for its predicted slot); a retiled window shows its last buffer in its new tile at once, cropped, and until it commits after acking the new size, its edge pixels repeat to fill the tile (never a blank area).
- Focus: prefer perpendicular overlap and nearest facing edge in the arrow's direction; otherwise nearest center. No wraparound.
- Pointer focus (`focus-follows-mouse = yes`, default; `no` = click only; applies on reload): real pointer motion focuses the window under the pointer (topmost wins, XWayland same). Windows moving under a still pointer (retile, animation, workspace switch, close) never move focus. No focus change while a button is held, during Mod drag/resize, under a popup grab, or while an exclusive-keyboard layer surface (launcher, lock) is mapped. Layer surfaces, popups and X11 override-redirect windows never take focus by hover. No pointer warp. A click focuses the window under it in both modes. When an exclusive-keyboard layer surface maps (screenshot, launcher, session menu, polkit prompt), every active popup grab ends with `popup_done`, so the first press reaches that surface instead of dismissing a popup.
- Move: swap with that neighbor, focus follows the window.
- Fullscreen: Mod+F and xdg_toplevel fullscreen requests share per-window state. Fullscreen covers the single output without borders and configures the client with the output size and `fullscreen` state. Leaving fullscreen restores tiled or floating geometry. Directional focus and swap do nothing while fullscreen.
- Ten workspaces, one visible per output. Keys 1-9 -> 1-9, key 0 -> 10. Discrete switches show the destination immediately at its layout positions. Send does not follow.
- Mod+W opens a centered overview with live, aspect-fit previews of workspaces with windows in their layouts. Cards keep their workspace numbers and update as windows arrive, leave or move. With Mod held, Tab or W selects the next occupied workspace in number order, wrapping to the first, and shows it behind the overview. If the selected workspace loses its last window, it stays active until the next selection. With every workspace empty, Mod+W leaves the desktop as it is. An open overview closes when the last window leaves. The complete desktop, including the panel, blurs while the overview opens and clears as it closes. Release Mod, or the modifiers of a custom opener, or click a card to switch. Escape returns to the workspace where the overview opened. During a window move, Shift+Tab or Mod+Shift+Tab carries the held window to the next numbered workspace, including an empty one, and cards ignore clicks until button release.
- Mod+W is active when an existing config omits the shortcut. An explicit `Mod+W` binding or `Mod+W = none` takes precedence. Shift+Tab has no default binding and reaches the focused app or panel popover; `Shift+Tab = workspace overview` restores it as the opener.
- Launcher is external and needs `zwlr_layer_shell_v1` (keyboard-interactive overlay), which wm implements. A positive exclusive zone reserves its size plus the margin on its anchored edge.

## Config

wm reads `--config <file>` or `$XDG_CONFIG_HOME/stilra/config` (default `~/.config/stilra/config`). A missing explicit path is an error. For a missing default path, wm creates parents and installs embedded defaults atomically. Installation failure logs once and parses the embedded text in memory.

The Home Manager module installs `stilra/config.managed` and the embedded defaults used to recognize settings in older generated files. When the managed source is present, Stilra loads it first, applies existing choices from `stilra/config`, then applies `stilra/config.local`. Settings in an old generated file that match the installed embedded defaults inherit the managed value. The original file stays on disk, including comments and ambiguous edits. An explicit `--config ~/.config/stilra/config` uses that file on its own.

Settings controls write only their changed keys to `config.local`. They preserve unrelated settings and leave Home Manager's source intact. A running compositor, Panel and Files session using the managed source reloads when a managed generation or local settings change. Restart the session when first enabling or removing Home Manager config management.

The greeter reads the selected account's config using the same managed precedence and a single 1 MiB read limit. It resolves relative wallpaper paths from that account's home.

`wm --default-config` prints documented defaults. User settings override them. `@default` keeps an optional value unset or follows the backend or base palette. Named rules require a name or match.

When the user path has no entry, `STILRA_DEFAULT_CONFIG` can name an existing system default. A settings write to that default publishes a user file seeded from the system text and preserves its other settings and comments. An explicitly chosen custom file is edited in place. Restart the session to pick up a newly added user file when wm started with the system default.

Panel, wallpaper and the portal install their own missing blocks in writable files when they start. Read-only files use component defaults for missing blocks. All components share the `theme` color tokens. Appending a block preserves existing text and uses an atomic replacement. A standalone component can start a file at the default path with its own block. The portal reads its initial settings from `screenshare` and receives live changes from wm. Calibrate saves to the compositor's `output` block.

```
layout centered {
    columns = 25% 50% 25%
    fill = middle, left, right
    extra = right
    empty = keep
}
```

Syntax: `name = value` settings; `name [label] { ... }` blocks; `#` comments to end of line outside quoted text and color literals; one setting per line. Unknown names are errors except where noted.

Top level:
- `profile-auto-dump = on|off` defaults to on. While profiling is active, three frame misses within one second or one frame over four refresh periods trigger a rolling dump. Automatic dumps are limited to one every five minutes and the latest 20 are kept.
- `panel = on|off|@default`, `panel { }`: see Panel. Unknown panel keys warn.
- `theme { }`: shared colors in `#rrggbb` or `#rrggbbaa` form. `frost = on` (default) blurs the backdrop of translucent shell glass within its rounded shape. `frost = off` makes shell glass opaque. Omitted tokens keep their built-in defaults. See the [default theme](../libs/toolkit/ui/src/default-theme.conf). Unknown tokens warn.
- `wallpaper = on|off`, `wallpaper { }`, `window { }`: see Translucency, blur, frost and Floating.
- `allow-tearing = on|off`: see Tearing control. `focus-follows-mouse = yes|no`: see Behavior.
- `workspace-swipe`, `keyboard-layouts`, `keyboard-keymap`, `input NAME { }`, `gestures { }`: see Input devices.
- `files { }`: see Files. wm accepts the block and skips its body, nested blocks included, without diagnostics.
- `image-viewer { }`: see Image Viewer. wm accepts the block and skips its body without diagnostics.
- `terminal`, `launcher`: command lines with flags, quoted like `start`. CLI beats environment beats config beats built-in. The built-in terminal is `alacritty` when found on `PATH`, otherwise `foot`. Use `terminal = foot` to select foot explicitly. The launcher defaults to `stilra-seek` when installed and enabled. A custom launcher works independently of Seek.
- `bell`: command line started when a client rings `xdg_system_bell_v1` (quoted like `terminal`); none by default, a missing program means no bell. See Small protocols.
- `bell-flash`: `on` flashes the output on a system bell. Default `off`. See Small protocols.
- `nested-host-key = <key>`: key that releases input capture when nested (default `Right Ctrl`); key names as in `keybinds` plus `left-|right-ctrl|shift|alt|super`, `menu`, `scroll-lock`, `pause`; spaces count as `-`. See Backends.
- `output { }`: `reference-white` in whole nits, 80–1000 (default 203), `vividness`, `brightness`, `night-*`, `icc`, see HDR; `scale`, `xwayland-scale = native | upscale` (default `native`), see Scale. `output NAME { enabled = yes|no }`: one output, see Outputs.
- `gaps { }`: `inner` and `outer` are non-negative whole logical pixels, default 0, and apply on reload. `inner` separates neighboring columns and stacked windows. `outer` insets the usable area inside output edges and layer-shell exclusive zones. Each value rounds once to physical pixels per output. Tight layouts can shrink gaps to leave room for tiles. Fullscreen and floating windows ignore gaps. A `layout` block can override either value with its own `gaps { }`.
- `layout <name> { }`: omit all layout blocks to select the built-in default from the output's logical aspect ratio. Defining any layout replaces the built-ins and makes the first configured layout the default.
- `keybinds { }`: one block; entries override the default table below.
- `app <app-id> { }`: one per application; `*` allowed at either end of the id; case-sensitive. X11 windows match by class. `app tag:<name> { }` matches toplevels by their `xdg_toplevel_tag_v1` tag instead of the app id (same `*` rules) for floating, workspace, silent, effects and border colors; keyboard `pass` rules and `start` use app ids only.
- `screenshare { }`: one block; see [Screen sharing](#screen-sharing).
- `animations { }`, `animations = on|off`: see Animations.
- `idle { }`: one block; see Idle and power.

`layout`:
- `columns`: widths left to right, as percentages or bare weights; normalized to the output width.
- `fill`: column for window 1, 2, ...; default left to right. Names: `left`, `right` (2 columns), plus `middle` (3 columns); any count: `1st`, `2nd`, `3rd`, `4th`... or `1`, `2`.... A column may repeat or be absent (absent and not `extra`: a spacer).
- `extra`: column that stacks all further windows; default the last in `fill`.
- `empty`: `collapse` (default) shares empty columns' width among the others; `keep` leaves them blank. A drop into a manually chosen column reserves all columns on its workspace until the workspace changes layout.
- Windows in a column stack vertically, equally split. Each workspace remembers its layout.
- A workspace with app tile reservations keeps the layout's full column widths and the rows for every position through its highest reservation. Slots use `fill` then `extra` or the built-in layout order. Ordinary tiles use the following positions. Manual drops can add rows to a chosen column. Cycling layouts applies the new layout's order to the same numbered positions.
- At a logical width at least three times the logical height, the built-in default is `centered`. The first window takes the middle 50%, the second takes the right 25% and the third takes the left 25%. Further windows alternate right and left, stacking vertically. Empty columns keep their width and accept Shift-drops. Gaps apply before splitting the available width.
- Other outputs default to `master-stack`. The first tiled window fills the usable area, including on a Shift-drop. Two windows split it evenly. With more windows, the master stays on the left and the others stack on the right.
- Automatic layout selection follows the output when a workspace is shown there and when its logical size changes. Cycling layouts selects a layout for the workspace until it is removed from the config.

`keybinds`:
- `<combo> = <action>`. Actions: `terminal`, `launcher`, `spawn <command>`, `focus|move left|right|up|down`, `fullscreen`, `float`, `layout next|prev`, `keyboard-layout next`, `panel clock|status`, `workspace|send 1..10`, `workspace overview`, `close`, `exit`, `share private|stop`, `screenshot region|output`, `none`.
- `spawn <command>`: runs the rest of the line as a command with flags, quoted like `start`; no shell. The program is looked up in `PATH` at config load; missing: notice as for `terminal`. Each press starts a new process.
- Combo: modifiers `Mod`, `Super`, `Alt`, `Ctrl`, `Shift` joined by `+`, then a US key name (including `Print`, `volume-up`, `volume-down`, `mute`, `mic-mute`, `brightness-up`, `brightness-down` or their XF86 names) or `code<N>` (evdev). `Mod` follows `--mod`.

`app`:
- `global-keys`: combos the app receives without focus, on any workspace; the focused client still receives them; a wm binding on the same combo wins.
- `exclusive-keys`: as above, but hidden from the focused client and winning over wm bindings.
- `floating = yes`: the app's windows start floating. Default `no` leaves dialog and fixed-size rules active.
- `opacity`, `blur`, `frost`: see Translucency.
- `start = <command> [flags...]`: run the command with its flags when wm starts, Words split on spaces; double quotes keep spaces; `\"` and `\\` escape. No shell. Absent: not started. Starts with equal deadlines run in config order. Reload schedules new app/command pairs once, cancels removed pending starts and leaves running children alone.
- `delay = <duration>` (ms, s or m): wait that long after wm is ready before `start`. Newly added starts count from the valid reload. Default: none.
- `workspace = 1..10`: the app's windows open on that workspace. Reloaded rules apply at the next map. Default: the workspace current at map time.
- `tile-slot = 1..32`: reserve a numbered tile on the same rule's explicit `workspace`. The first matching tiled window to map into a free slot takes it, using the existing app ID, tag or X11 class rules. Floating windows use ordinary placement. Later matching windows also use ordinary placement while the slot is occupied. No launch or map waits for an earlier slot. Unmapping the occupant releases its slot for the next new map, including a reopened app. Minimizing or toggling float keeps the claim. Lifting the window with a move drag or sending it to another workspace releases the claim. A released slot drops out of the arrangement: claimed and never-used slots keep slot order at consecutive layout positions, and once no never-used slot remains the workspace uses the ordinary layout with claimed windows in slot order. A manual swap trades positions. Dropping a window into a column that holds a vacant configured slot claims it, and the preview shows the resulting tile; other drops into a chosen column leave the window unclaimed. Reload preserves placements at slot numbers still configured and releases removed slots.
- `silent = yes`: do not switch to that workspace when the window opens. Keep existing focus. Silent autostart commands receive no activation token. Default `no`: wm switches to the destination and focuses the window at map time.
- Press and release reach each matching client's keyboards once; releases follow the press recipients through focus and modifier changes; unmap releases held keys.
- Deliberate protocol stretch: unfocused keyboards receive modifiers and key without enter or leave. Without an `app` rule, only the focused client receives keys.
- `share-direct = ask|allow|deny`: overrides `screenshare.direct` for direct capture clients. For this key the label matches the client's executable basename (`/proc/<pid>/exe`, e.g. `app obs`), not its app id. Precedence: `share-direct`, then a saved `always` answer, then `screenshare.direct`.
- Direct capture denies executable paths that cannot be represented as UTF-8. An approval for a path containing a carriage return or newline applies to the current request only when the user chooses Always.
- `share-dmabuf = yes`: portal sessions of this frontend app id are also offered DmaBuf (udmabuf) buffers. Default `no`: MemFd only.

Tooling:
- Report all errors with `file:line:column`, underlined source and expected or nearest valid name.
- `wm --check-config [file]` (alias `--check`): validate and exit 0/1. Starts nothing and writes nothing.
- Reload on save (inotify, no polling): a valid save or replacement of the config symlink applies at once. Workspaces keep their configured or selected layout by name when available. A removed layout falls back to the current default.
- Invalid file at startup: wm starts with the embedded default file. Validation mode exits with a failure.
- Invalid file on save: the running config stays; wm shows an on-screen banner (in-house bitmap font) and prints the same text to stderr. The banner lists each error in plain words: line number, the offending line with the word marked, what is wrong, and the fix or nearest valid name. It shows up to eight errors and a remaining count. Every save updates it; a valid file clears it.
- Banner: centered at the top, at most 70% of output width. Glyph scale 2 through 2560 px, 3 above. Headline gives the count; wrapped error groups have one blank line between them. Source is dimmed; the offending word uses the accent color.
- Missing configured launcher or terminal on shortcut: show the program name, setting and config path for three seconds, then restore any config errors. An unavailable built-in launcher is silent.
- Diagnostics use setting names and suggested fixes.

### State across restarts

| Component | Durable settings and persistent records | Session or operation state |
|---|---|---|
| wm | Shared config holds output placement and color, workspace layout definitions, window and startup rules, input profiles, keymaps, bindings, animation, idle and backend policy. | Active workspace, selected layout, keyboard group, window placement and focus, and software brightness and night light overrides. |
| Panel | Shared config holds clock, calendar week format, fonts, dock pins and order, and tray order and visibility. NetworkManager, BlueZ, the audio server and the system backlight own their settings. Remembered network secrets use Secret Service. | Popups, previews, calendar browsing, launch feedback and current media playback. |
| Notifications | Shared config holds Do Not Disturb, sound and delivery preferences. | The session daemon owns a bounded history, live actions and toast expiry. |
| Files | Shared config holds Details or Grid, sorting, hidden files, both zoom levels, and the last successful compression format. Bookmarks use the configured bookmark store. Default apps use system MIME associations. | Sidebar collapse, directory, navigation history, selection, scroll, clipboard, undo, and open menus and dialogs. |
| Image Viewer | Shared config `image-viewer { transition = none\|fade\|slide }`, default slide, for the standalone and Files-embedded viewers. | Current image, position and any running transition. |
| Wallpaper and Calibrate | Wallpaper reads image and placement from shared config. Calibrate saves output measurements there. | Image caches and unsaved calibration adjustments. |
| Screen sharing and global shortcuts | Shared config holds capture policy. Portal grants, remembered shortcut assignments and direct capture answers use private stores. | Picker choices, temporary grants, streams, sharing pause and private mode. |
| Greeter, lock, PolicyKit and OSD | Last successful greeter user and session are remembered in a private store. System services own authorization and power policy. | Credentials, auth prompts, lock state, overlays and pending power confirmations. |
| Screenshot | Saved captures are files. | Capture target and options, countdown, editor tool and style, undo and unsaved edits. |
| Bench and profiling tools | Measurement reports are files. | Capture and benchmark run options. |

## Keybindings

`Mod` = Super; `--mod alt` makes it Alt; nested on a host without shortcut inhibit falls back to Alt. The table lists defaults overridden by `keybinds`; use `none` to remove one. Matching uses evdev keycodes and tracked modifiers.

| Keys | Action |
| --- | --- |
| Mod+Return | terminal (`alacritty`, then `foot`; `--terminal`, `WM_TERMINAL`) |
| Mod+Space (Super+Space by default) | launcher (`stilra-seek`; `--launcher`, `WM_LAUNCHER`, `launcher`) |
| Mod+E | spawn files (see Files) |
| Mod+L | spawn lock (see Session lock) |
| Mod+Escape | spawn `osd power` (see OSD) |
| Print, Shift+Print | open the screenshot editor, save the full output (see Screenshots) |
| XF86 volume, mute, mic mute, brightness keys | start `osd` to adjust the setting and show its indicator (see OSD) |
| Super+M | toggle mute on the default microphone, like XF86AudioMicMute (see OSD) |
| Caps Lock | toggles the seat's locked modifier silently |
| Mod+Arrow | focus in direction |
| Mod+Shift+Arrow | move window in direction |
| Mod+F | toggle fullscreen |
| Mod+N, Mod+S | open panel from clock, status |
| Mod+T | toggle floating |
| Mod+Left button drag | float and move window |
| Mod+Right button drag | float and resize window |
| Mod+Tab, Mod+Shift+Tab | next, previous layout on the current workspace |
| Mod+W | open the workspace overview and select the next workspace |
| Alt+Tab | focus the next window on the current workspace, including minimized windows, when Mod is Super |
| Mod+1..9, Mod+0 | switch to workspace 1..9, 10 |
| Mod+Shift+1..9, Mod+Shift+0 | send window to workspace 1..9, 10 |
| Mod+D, Alt+F4 | close focused window; only toplevels (xdg, X11) close: with a layer surface focused it closes the current workspace window, or nothing |
| Mod+Shift+E | exit wm |
| Mod+Shift+P | share private: toggle private mode |
| Mod+Shift+F12 | `profile-dump` saves up to ten seconds of rolling traces and shows the report directory |
| Mod+Shift+X | share stop: stop every capture session |

When the dump shortcut cannot find `stilra-profile`, its banner names the command and the session PATH.

`profile toggle` starts or stops the rolling compositor and component
recording. Bind it under `keybinds` to enable it. It has no default shortcut.
Set `STILRA_PROFILE=1` before starting the session to enable recording from startup. The dump shortcut shows how to enable recording when it is off.

## Seek

- Super+Space opens Seek under the stock modifier. The `launcher` action also works from custom bindings. Seek starts on demand and exits when dismissed.
- Config files from the old default generator use Seek when they still contain the original Look launcher stanza. Explicit launcher commands retain priority.
- Seek opens immediately on the focused output with the query field's top a quarter of the output's logical height down, at any scale, and stays horizontally centered. On short outputs the field moves up just enough to keep the whole result area on screen. It narrows on smaller outputs and expands its results down from the fixed query field. Escape dismisses it without moving the field.
- Stilra lifts external Look's centered Wayland overlay so its query normally appears near 72 logical pixels from the top of the layout area. An overlay that already sits higher keeps its position. Look controls the canvas and its contents. Look 0.7.6 can clip its own content on narrow outputs, including with its Compact layout.
- Type in the single search field to find XDG applications, visible files and folders by name. Application matches come first. Longer names tolerate one typo, including adjacent transposed letters such as `friefox`. Seek also searches game folder names directly under the `steamapps/common` directories of installed Steam clients and their configured libraries. Other hidden paths and symlink results are skipped.
- Exact names rank ahead of prefixes, substrings and typo matches. Type a parent path such as `Documents/Stilra` to narrow by location. Within equally close matches, Seek prioritizes commonly launched results and commonly visited folders in Files. The ranking cache is local and bounded. Search runs on demand while Seek is open.
- The result list shows desktop-entry icons and aspect-fit thumbnails of supported local images when available. Up and Down change selection, Enter opens the selection in its default application or starts the selected app, and Escape dismisses Seek and returns focus. Opening and dismissing Seek leaves the focused window's look and activated state unchanged. A window launched from Seek takes focus and activation.
- Type arithmetic with numbers, parentheses and `+`, `-`, `*`, `/`, `%` and `^` to see the result. Enter or Copy copies it to the clipboard. Expressions run without a shell.
- Seek follows the session's reduced-motion setting. To install it separately, use the `stilra-seek` flake package. Set `programs.stilra.components.stilra-seek = false` to omit the module component, or use `desktop.override { enableSeek = false; }` for a bundle without Seek.

## XWayland

- `--xwayland lazy` (default) reserves a display and starts rootless Xwayland on the first connection. `on` starts it at startup. `off` disables the display. Children inherit `DISPLAY` and `XAUTHORITY` when enabled.
- The Nix `wm` package supplies Xwayland independently of the session `PATH`.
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

- `STILRA_SESSION_BACKEND=headless` starts the session compositor on virtual outputs. `STILRA_HEADLESS_RENDERER` selects its renderer. The default session backend is `kms`. The launcher rejects unknown backend names before importing the session environment.

- The `stilra` Wayland session runs `stilra-session` with `DesktopNames=wm`. The NixOS greetd module enables sourcing the system and user profiles by default. The launcher uses the local account's passwd shell when available and imports `SHELL`, `PATH`, the runtime directory, available XDG data and config paths, and its Wayland socket and desktop environment into D-Bus activation and systemd user services. See [Diagnostics](#diagnostics) for logs. Ctrl+Alt+Backspace exits even with custom bindings.
- When wm is ready to accept connections, the launcher imports its reserved `DISPLAY` and `XAUTHORITY` alongside the Wayland environment. It then starts `stilra-session.target`, which activates `graphical-session.target` for desktop services such as the portal frontend. The launcher forwards shutdown signals to wm and reaps it on exit. On normal exit, crash, or session shutdown it stops both targets, overwrites the imported D-Bus activation values with empty strings, and removes the imported variables from the systemd user manager.
- At startup wm caps `RLIMIT_RTTIME` at RTKit's `RTTimeUSecMax`, preserving tighter inherited limits, then requests `SCHED_RR` priority 1 for the compositor thread. If that fails, it tries RTKit nice priority −5 or the closest value the broker allows, then local nice priority −5. It logs the result once at info level.
- The launcher imports `STILRA_SESSION=1` into D-Bus activation and the systemd user manager, then clears it with the other session variables at logout. wm passes the marker to its children. The portal backend advertises `UseIn=wm` and uses `wm-portals.conf`. A D-Bus request to launch it without the marker fails quietly.
- Stilra routes the Settings portal to `wm-portal`. The backend reads the shared theme at startup and publishes `org.freedesktop.appearance` with `color-scheme` 1 for a dark `popover` background or 2 for a light background, and `accent-color` as normalized RGB from `accent`. Restart the session to apply appearance changes to other applications.
- The launcher defaults to `GTK_THEME=Adwaita:dark` for dark themes and `QT_QPA_PLATFORMTHEME=xdgdesktopportal` for Qt clients with the portal theme plugin. It preserves explicit toolkit environment values and scopes the defaults to the session. GTK and Plasma config files remain under user control.
- wm sets for every child (spawned commands, autostart, companions, `wm-portal`), overriding inherited values: `XDG_SESSION_TYPE=wayland`, `XDG_CURRENT_DESKTOP=wm`, `WAYLAND_DISPLAY`, `NIXOS_OZONE_WL=1`, `ELECTRON_OZONE_PLATFORM_HINT=auto`. `DISPLAY`, `XAUTHORITY`: see XWayland.
- `wm-portal` at startup, after claiming its bus name: pushes the same variables with D-Bus `UpdateActivationEnvironment` and systemd user `SetEnvironment`, then `TryRestartUnit xdg-desktop-portal.service` once if the service is active and `/proc/<MainPID>/environ` lacks `XDG_CURRENT_DESKTOP=wm`.
- App scopes: wm sends `scope_request(pid, desktop_id)` to the portal for labeled `start` commands and app shortcuts. The portal calls systemd `StartTransientUnit` for `app-wm-<desktop_id>-<random>.scope` (16 hex digits). Scope names use the desktop ID, `app` label or executable basename, escaped per systemd unit-name rules (`-` becomes `\x2d`). The portal frontend derives the app ID from the scope when a matching desktop entry exists.
- Portal started but not ready yet: scope requests wait for `ready` (at most 64). No portal running (crashed, respawn pending): dropped.
- Files and the panel dock start apps in separate systemd user scopes under `app.slice`. Stilra scopes stop with `stilra-session.target`. Without a user manager, apps run as orphans in separate Unix sessions and inherit the login cgroup. App output goes to persistent app logs when available, otherwise to `/dev/null`.
- Portal command: `WM_PORTAL` (command words); unset: sibling `wm-portal`, else `wm-portal` in `PATH`; empty or absent binary: portal ScreenCast and Screenshot stay off.
- `wallpaper` and `panel` companions: sibling binary, else `PATH`. Both read the shared config. `panel = off` and `wallpaper = off` disable them (`panel { enabled = no }` too). Absent: feature off.
- `lock --watch` companion (lock screen service): same rules; started with the panel, off under `WM_TEST_COMPANIONS=off`. The idle `lock` stage runs plain `lock`. `lock --idle` needs no wm support: the stage covers it.

## Floating

- A window is tiled or floating, per window. Floating windows keep their own position and size, stack above tiled ones, and stay on their workspace. Focus or click raises.
- `Mod+T`: toggle floating on the focused window.
- `Mod+Left button` drag on any window: it becomes floating if tiled and follows the pointer.
- `Mod+Right button` drag: resize from the corner nearest the pointer; a tiled window becomes floating first.
- Client title bars (client-side decorations): `xdg_toplevel.move` and `.resize` requests do the same as the Mod drags, so dragging a title bar floats and moves the window. `set_maximized` returns it to tiling; `unset_maximized` floats it. X11 `_NET_WM_MOVERESIZE` maps the same way.
- Switching workspaces during a left-button move carries the held window onto the destination. The pointer offset and grab stay in effect until button release. If the destination is on another output, the two outputs swap workspaces so the held window stays under the pointer.
- Size on first float: the client's preferred size (configure 0x0), centered under the pointer for a drag, on the output for `Mod+T`. Later floats restore the last floating geometry.
- Back to tiling: the window returns to its previous slot if it still exists, else the last slot.
- While moving a floating window with the left button, press Shift to toggle the placement preview. Releasing Shift leaves it on. Press the key again or press Escape to turn it off and continue moving. Release the button with the preview on to tile at the highlighted slot with the retile animation. With the preview off, the window stays floating.
- A left-button move of a window tiled by a placement drop starts at its current tile and preserves the pointer offset within it.
- An empty, unreserved built-in master-stack layout uses the whole usable area for the first drop. Otherwise the nearest configured column on the output under the cursor receives the drop. If the column matches the normal opening slot and the layout has no manual column reservations, the drop uses the normal opening slot and its resulting geometry. Otherwise the window fills the chosen empty column or joins the bottom of its stack and reserves the columns. The preview places an opaque outline beneath floating windows around the resulting tile, including when a stack gains a row.
- Set `tile-drag-key` in the `window` block. `Shift` (either Shift key) is the default. Named keys and evdev `code<N>` work. Escape always cancels.
- Floating automatically: windows with a parent (dialogs), windows whose min and max size are equal, and apps with `floating = yes` in their `app` block. Dialogs center on their parent.
- Limits: client min/max size respected; at least 32 px of the window stays on the output.
- `Mod+Arrow` picks floating and tiled windows alike by geometry. For overlapping windows, use center direction; ties prefer the nearer center. `Mod+Shift+Arrow` on a floating window moves it by 5 % of the output. Fullscreen works on floating windows.
- Drags never wait for the client: the window moves with the last committed buffer; resize configures are throttled to one in flight.
- The border hugs the committed window geometry (the whole buffer without one), not the configured size: a resize drag asks for a size clamped to the client's min/max, and the border follows once the client commits its answer (size increments may make it smaller).
- Trace: `float <window id>:<0|1>`.

## Window states

- `xdg_toplevel.set_minimized` hides the mapped window. Version 5 advertises minimize, maximize and fullscreen in `wm_capabilities` before the first configure.
- X11 `WM_CHANGE_STATE` with `IconicState` and `_NET_WM_STATE_HIDDEN` requests minimize; removing the hidden state restores. While minimized, wm publishes `IconicState` in `WM_STATE` and `_NET_WM_STATE_HIDDEN` in `_NET_WM_STATE`.
- Minimized windows leave the layout and the remaining windows retile. Focus advances to the next visible window when the focused window is minimized. Restoring returns the window to its saved tile slot, clamped to the available slots, or its saved floating geometry.
- Dock activation, Alt+Tab, valid xdg activation and X11 `_NET_ACTIVE_WINDOW` restore and focus the target. A `_NET_ACTIVE_WINDOW` request for a window under a `silent` app rule counts only when the target is focused already or shares its `_NET_WM_PID` with the focused window (X11 has no tokens); any other request, including pager requests, marks the target urgent, keeps focus and workspace, and logs `x11 activation focus|urgent` in category `surface`. Bind `window next` to change the window cycling shortcut. Server-side decoration draws borders. Use the dock menu to minimize windows without client-side buttons.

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
- KDE blur: `org_kde_kwin_blur_manager` v1 uses the same surface blur. A blur object's `commit` stages its region for the next surface commit. An empty or unset region covers the whole surface. `unset` or `release` clears the effect on the next surface commit. An ext effect object takes precedence. KDE objects created while another effect owns the surface have no effect.
- For a translucent Alacritty window with blur, set `opacity = 0.7` and `blur = true` under `[window]` in `alacritty.toml`.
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
    outline-active   = #f5a524     # #rrggbb or #rrggbbaa; defaults to accent
    outline-inactive = #363e44
}
```

- Curves: `linear`, `ease`, `ease-in`, `ease-out`, `ease-in-out` (CSS cubic-bezier). `off` or `enabled = no` makes that change instant. A valid reload applies to animations started after it.
- Open: the window fades 0 -> 1 and scales 92 % -> 100 % about its tile center, starting at its first buffer. It has keyboard focus and input from that moment.
- Close: the client and surface go at once; a snapshot of the last buffer fades out and shrinks to 92 %. Windows hidden from screen sharing, held for direct presentation, fullscreen or being dragged close instantly.
- Retile: when a tiled window's rectangle changes (open, close, swap, layout switch, reserved space), it moves from the rectangle drawn now to the new one. While it animates and the client has not committed the new size, its current buffer is stretched over the animated content area; after the animation, edge padding applies as in Behavior.
- Workspace gesture: the old workspace slides out and the new one slides in horizontally, from the right for a higher number and from the left for a lower one. The workspace animation setting controls the slide after the gesture ends.
- Focus: the outline color fades between `outline-inactive` and `outline-active`; only border strips are redrawn, window content and blur caches are untouched. Translucent outline colors blend over what lies beneath.
- No animation while an interactive move or resize follows the pointer, or for fullscreen windows (enter, exit, open, workspace): direct presentation starts at once. Floating windows do not retile.
- Animations advance once per frame on the existing frame clock; input never waits on them. With none running, nothing wakes. Each frame damages only the old and new animated rectangles (border strips for focus). While a window moves, direct presentation and frame-image composition stay off. Vulkan draws moving and fading windows, closing snapshots and windows sliding out.
- Tests: `WM_TEST_TIME_SCALE` divides durations; `WM_TEST_ANIMATIONS=off` forces animations off (flow default); `WM_TEST_ANIMATION_FRAMES=<dir>` writes every software frame as PPM; `--dump` requests wait until animations rest.

## Panel

The standalone `panel` owns the rail and drawer.

- Stilra's authentication, network secret and SSH askpass prompts are excluded from the dock. Ordinary application windows remain eligible.

- Primary panel actions show hover and held tint. They activate on release over the original enabled target. Leaving the target cancels activation even if the pointer returns before release. Slider tracks adjust on press and keep the horizontal adjustment cursor during a drag. Text fields keep the text cursor.
- The rail spans the left edge of the output. It is 72 px wide with square corners and an inner border. Frost covers its full width at every output scale. The rail reserves its own width before the configured window gap. The Dashboard, system tray popovers and LIVE have an 8 px gap beside the rail and 12 px corners shared by the glass, tint and border. Dock previews and app and tray context menus also have 12 px corners. Context menus have an opaque fill.

```
panel {
    # font    = Inter           # optional UI face override (family, .ttf or .otf)
    mono      = Noto Sans Mono
    clock     = 24h             # 24h | 12h
    week      = iso             # iso | none: week numbers in the calendar
    dock      = Alacritty firefox files      # bookmarked apps (desktop file IDs, in order); unset: first installed terminal, browser, file manager (prefers files)
    icon-theme = Papirus-Dark   # freedesktop icon theme for app icons
    tray      = yes             # enable the StatusNotifier tray in a Stilra session
    tray-hidden = ""           # space-separated StatusNotifier item IDs to hide
    tray-order = ""            # space-separated StatusNotifier item IDs in priority order
    do-not-disturb = no        # yes | no
    enabled   = yes             # no: wm does not start the panel; `panel = off` at top level does the same
}
```

- Active and attention StatusNotifier items sit above system indicators on the rail surface. The two groups share icon dimensions and hover and pressed states. App-provided symbolic variants use the theme foreground, and full-color icons keep their original colours. Muted, recording and attention states can use the accent. Passive items and IDs in `tray-hidden` are hidden. Hover shows application and system tooltips. Left click activates or opens a menu-only item, middle click secondary-activates, the wheel scrolls, and right click opens the application's menu. Existing session watchers keep ownership. XEmbed icons are unsupported.
- The tray shows registered IDs from `tray-order` first, then other registered items in registration order. Configured IDs retain their priority while offline. The item ID is its StatusNotifier `Id`, with the app icon name as fallback when it can serve as a config token. Items sharing an ID share its settings. In `programs.stilra.settings.panel`, `tray-order` and `tray-hidden` accept lists such as `[ "chat" "sync" ]`. An empty list clears the corresponding preference.
- Drag a third-party tray icon onto another to move it to that slot. The target shows a held tint. Leaving the rail or pressing Escape cancels the drag. Right-click the clock or use Menu or Shift+F10 with the clock focused to show or hide individual tray items, including overflow and hidden offline items. This menu remains available when all icons are hidden. Changes save to the shared panel config or its local overlay.
- Up to seven tray items and system indicators use one column and a stacked clock. More use a two-column grid and a one-line clock. The dashboard chevron and clock stay anchored as items change. If the rail runs out of space, trailing tray entries stay off the rail. The clock uses tabular numerals in the configured UI body face, shows the date on hover, and opens the calendar on click.
- Workspace cells, dock tiles, and tray and status cells have 4 px gaps. The upper divider has 8 px above and below it. The lower divider is centered between the chevron and clock. The stacked clock has 20 px between its line centers.

- Panel reads the `panel` and `theme` blocks from the wm config file (same path rules and syntax as `## Config`). Unknown keys or bad colors: warning on stderr, default kept.
- Monospace labels use the configured UI body face and its fallbacks when no usable monospace family resolves.
- Dock launches run the desktop entry's `Exec` with the panel's session environment and a fresh activation token when available. Apps stay open when the panel restarts.
- A running AppImage joins the pin for its observed executable path. The pin shows the running indicator and activates or cycles through the app's windows. Closing the last window leaves the launcher in place for the next launch.
- Right-click a dock tile to launch its app, open a new window, select an existing window or manage its pin and windows. Tray submenus open beside their parent row and follow the submenu hover rules under Files menus.
- Pin a running app from its dock menu when the panel has a desktop entry or can match the window to an AppImage launched from Files. The pin relaunches the original AppImage file. A visible saved tile can be unpinned after its launcher disappears.
- Drag a local desktop entry, executable or AppImage from a Wayland app onto the dock to pin it. Imported entries and generated launchers are saved under the user's applications directory. AppImage launchers use embedded artwork when it is available. Drag a pinned tile to reorder it, or drag an installed running app's tile to pin it.
- The dock opens a gap at the insertion point over 150 ms and fits a ghost icon between its neighbors. The blank space up to one tile after the last app accepts an end drop when it fits above the status area. Moving off the dock closes the gap. Invalid offers show the no-drop cursor. Dropping saves the new pin order across panel restarts and preserves the other config settings. With animations disabled the gap moves immediately. Window title drags and move shortcuts keep their existing behavior.
- Dock app artwork uses the running window's toplevel icon first, then the desktop entry icon (app ID, `StartupWMClass`, or `Exec` basename), then the running AppImage's embedded icon, then the app ID in the icon theme. The letter badge appears when no artwork is available. AppImage extraction runs on a worker and icon results are cached.
- Tray items with no usable StatusNotifier artwork look up their item ID in the same app icon cache.
- Hover a running dock tile for 500 ms to open its frosted window preview popup, including for a single window. One or two windows use 214×134 aspect-fit images in a row with an 8 px outer inset and a close button on pointer hover. Three or more windows use 160×100 aspect-fit images, visible close buttons, a 12 px outer inset and 16 px card gaps. The compact grid shows up to two columns and two rows at once, with fewer on small outputs. Scroll by wheel or click the scrollbar to reach further rows. Click a gap to focus the popup for the keyboard, use arrow keys to select a card and reveal its row, and press Enter to activate it. The compact grid draws a focus ring around the keyboard selection. Each card keeps the app icon and title above the preview.
- Select a preview to switch to its workspace and output, restore it if minimized, and focus and raise it. The tile's hover area extends to the rail edge toward the popup. The popup stays open while the pointer is in that area or inside the popup. A 300 ms dismissal delay lets the pointer cross the gap between them. Hover another dock tile to switch previews. Escape dismisses the popup immediately. Thumbnails update on damage while the popup is open. The compositor authorizes this capture from the panel child by matching the Wayland peer PID and checking its sandbox status. Dock thumbnails have no screenshare indicator.
- The dock keeps minimized windows in its task list. Their menu titles say “minimized,” and the running indicator is hollow when all windows of an app are minimized. Click the app tile or a window title to activate and restore a window. The dock menu's Minimize window action uses `zwlr_foreign_toplevel_handle_v1.set_minimized`. The handle also accepts `unset_minimized` to restore without requesting focus.
- For dock launches and token-bearing app launches from Files or wm shortcuts, the rounded dock backing pulses between its normal fill and soft accent every 800 ms. The icon eases up by 4 px and settles with a slight overshoot inside the tile. Unpinned apps get a temporary tile. On first window map, the icon returns to rest and the tint fades into the running state. The map is matched by activation or X11 startup ID, with app ID or WM_CLASS as fallback. When no window maps within 10 seconds, the motion stops, the tint fades out, and the temporary tile goes away. The cursor stays standard.
- When Files runs an AppImage or a dock launch uses a desktop entry with an absolute AppImage executable, the pending tile uses its embedded artwork. A neutral executable icon fills the slot while artwork is loading or unavailable. Artwork is loaded once per cached path on the AppImage worker.
- Config change (file rename/write completion): panel re-reads and redraws without restarting. wm starts the sibling `panel` executable (else `PATH`) unless `panel = off` or `enabled = no`, passing `--config <path>` when a config file exists. Turning it off stops the child. Editing either block keeps its PID. Exit and retry follow the wallpaper rules. Panel reads history from the selected Stilra notification service and reports history unavailable for an unmanaged daemon.
- The rail chevron and Super+S open the full Dashboard. Wi-Fi, Ethernet, VPN, Bluetooth, Sound, Brightness, Notifications, Battery and Media open their own popovers beside their highlighted rail sources. Click the same source again or press Escape to close its popover. Rounded popovers grow from the rail edge and source center. Clicking the source during dismissal reverses the motion from its current position. In the Dashboard, Escape first closes the active dropdown. The rail's reserved width stays fixed. Controls track their services as devices appear or leave.
- Wi-Fi shows signal strength and a security icon for each network. Wi-Fi, VPN, Bluetooth and sound use a tinted row with a leading accent for active choices. Bluetooth device rows place trust actions next to their device and discovery after the device list. Ethernet reports the active connection's network details. Notifications has a Do Not Disturb switch and notification history.

### Notifications

The desktop installs and starts `stilra-notify` separately from Panel. Run
`stilra-notify [--config FILE]` inside an existing Wayland session to run it
standalone. The daemon owns `org.freedesktop.Notifications` on the session
bus. Panel uses its separate history interface, reads an initial snapshot on
connect, and updates when history changes.

```conf
notifications {
    backend = native
    do-not-disturb = no
    sound = yes
    position = top-right
    margin = 12
    width = 320
    visible-count = 3
    timeout-ms = 5000
    mute = "org.example.Chat"
    exclude = "org.example.Telemetry"
}
```

Native positions are top or bottom with left, center or right alignment.
Margin and width are logical pixels. The stack fits the available output
height and limits visible cards. The daemon reloads a valid file in place.
Exclusion wins over mute. Identity is the exact case-sensitive
`desktop-entry` hint without a trailing `.desktop`, falling back to the
app name. Excluded notifications enter neither the toast stack nor history.
Mute silences sound while preserving display and history. The Notifications
block owns DND. An older Panel `do-not-disturb` value is the fallback until
the new setting exists.

Native cards show app identity, title, wrapped body, artwork, available
actions and progress when the sender supplies it. Click the card to run a
default action, or click a labeled action. To use the keyboard, click the
card surface, Tab to an action and press Enter. Dismiss closes the live
notification. Mark read removes it from history. Expired entries retain
their title and body. Their actions cannot run. Transient entries stay out
of Panel history. Resident notifications stay open after an action until
dismissed or expired. A zero timeout is sticky. Normal expiry pauses while
the user interacts with native cards. Native inline reply accepts text
through the keyboard and sends it to the originating application.
Running an action, clicking the card, dismissing it or replying handles a
notification, in a toast or in Panel history. Handled entries stay in history
but the rail bell badge counts only unhandled ones, so it clears once nothing
unhandled remains. Expiry leaves an entry unhandled.
Toast action buttons use the shared button and show the pointer cursor.

Panel history shows each entry as a card with its image (a bell when it
has none), app name, bold summary, the full body wrapped to the card, and
buttons for the actions of open entries. The × at the top right is Mark
read; Clear all follows two or more entries. Tab reaches × before the
action buttons. The header's Do not disturb switch ends at the cards'
right edge, on the same row as the Notifications title.

DND hides existing cards, silences new arrivals including critical
notifications, and keeps eligible arrivals in history. Turning DND off
displays future arrivals. Screen lock and sharing hide native and managed
popups and silence delivery while keeping eligible history.

Images use the first usable image-data hint, image path, app icon or legacy
icon data. Paths must be local, and image files use PNG or JPEG. Theme
names resolve through the icon theme. The body supports bold and underline
plus XML text escapes. Markup has no executable behavior. File sounds
must be local; named sounds use the freedesktop sound theme. Playback uses
the session audio output and respects its volume and mute. A replacement,
redraw or history action does not replay sound.

```sh
notify-send -a 'Stilra example' -i dialog-information 'Photo ready' 'The <b>edited image</b> is ready.'
notify-send -h string:sound-name:message-new-instant 'New message' 'An eligible arrival plays a sound.'
notify-send -h boolean:suppress-sound:true 'Silent reminder'
```

To select managed mako, set `backend = /absolute/path/to/mako`, or
`backend = mako` when the executable is on the compositor's PATH. Stilra
starts mako on a private D-Bus connection and forwards eligible
notifications through that bus. Mako renders the popups using its own
appearance config. Stilra owns the public name, DND, sound, and Dashboard
history in both modes. Keep mako's public-bus activation and user service
disabled when using the managed renderer.

```nix
programs.stilra.settings.notifications = {
  backend = "${pkgs.mako}/bin/mako";
  do-not-disturb = false;
  sound = true;
  timeout-ms = 5000;
  exclude = "org.example.Telemetry";
  mute = "org.example.Chat";
};
```

For an unmanaged daemon, set `notifications = off` (Nix
`programs.stilra.settings.notifications = false`) and use that daemon's
usual startup or activation. Panel stays usable. Its common DND and
history interface requires the Stilra delivery service. Mako's own
`makoctl history` and modes remain available in an unmanaged session.
- Sound opens with output mute, volume and a chevron. Open the chevron to see Devices and Applications. Devices shows output and input together with level and mute on the active endpoints. Applications shows each stream's level and mute. Media places its track and transport controls directly on the popover glass. Hover or focus an ellipsized Sound, Media or Sharing name to read it in a tooltip. The tooltip wraps long names within the available space.
- The full Quick Settings header groups battery charge, aggregate CPU use and physical RAM use as percentages. CPU uses the change in kernel counters and RAM excludes available memory. Entering the tray with the pointer or keyboard takes one baseline sample. On open, the dashboard compares a recent baseline with a new sample or takes two samples at least 50 ms apart. CPU and RAM refresh once a second while a full dashboard is open. An unavailable reading shows a dash. The battery popover shows charge and a remaining time or time to full when UPower supplies an estimate. Otherwise it shows the power state or indicates that a time is unavailable.
- Do Not Disturb takes effect immediately and is written back after dispatch.
- Open the calendar with the clock or Super+N. It uses the Dashboard's frosted surface, 8 px gap, 14 px insets and 12 px corners. It grows from the clock center and reverses from its current extent if reopened during dismissal. With animations disabled it opens and closes immediately. The Dashboard finishes closing before Calendar opens. Browse months with the arrows, mouse wheel or Left and Right keys. Today or Home returns to the current month. Tab and Shift+Tab move focus through the visible controls and days. Enter or Space activates the focused control or selects the focused day. Month browsing keeps day focus in the same grid position. The week setting controls the ISO number column. Escape, the clock or an outside click closes the calendar and returns keyboard input to the opener.

- Click the rail media indicator to open the active player's media card. Use the card's transport buttons to control playback. Click the rest of the card to switch to the player's workspace and focus its window when the panel can identify it.

## OSD

The optional `osd` component shows a bottom-center indicator for volume, brightness and keyboard layout. The indicator updates in place and hides 1.5 s after the last change. Switching the configured layout by shortcut or through the panel shows its name. The native backend seeds Caps Lock from the keyboard or console LED, and the nested backend receives the host modifier state. The greeter and lock screen show Caps Lock state beneath the password field.

`osd volume-up|volume-down|mute|mic-mute|brightness-up|brightness-down` adjusts the default Pulse device or backlight. Volume and brightness step by 5%; volume-up unmutes. Missing services log to stderr. `osd caps [on|off]` reads the keyboard LED when no state is passed. `osd layout <name>` shows the layout name.

To rebind Super+M, set `Super+M = none` and assign `spawn osd mic-mute` to the desired combo under `keybinds`. Super+M uses Super even when `--mod alt` is set.

Super+M and XF86AudioMicMute toggle the current default Pulse source. After the server confirms the source state, a small frosted tile centred on the output shows a red slashed microphone when muted and a neutral microphone when live. The tile passes pointer input through, keeps keyboard focus in the current app, and fades out within 1.5 s.

`osd power` opens the power menu with Lock, Log out, Suspend, Restart and Power off. Lock starts `lock` or calls logind, Log out sends SIGTERM to wm, and the other actions call logind. Log out, Restart and Power off ask for confirmation. Escape backs out of confirmation or closes the menu. Clicking outside dismisses it.

## Files

See [worker lanes](decisions/0005-files-worker-lanes.md).

- Start: `Mod+E` (`spawn files`), panel dock (`files.desktop`), or `files [--config FILE] [path]`. The running instance in Stilra owns `org.freedesktop.FileManager1`. Outside Stilra, a manual launch uses the dedicated `org.stilra.Files` name. Later invocations send `ShowFolders` to that owner and use its config. Files exits when its last window closes. While running in Stilra, `ShowItems` reveals local file URIs in their parent folders. `ShowItemProperties` opens Properties for the requested selection. Without a session bus, CLI launches run independently.
- Native picker requests open a separate Files window with normal folder navigation, views and thumbnails. Callers choose single file (default), multiple files, or a destination folder. File modes start with all accepted types and allow narrowing to a supplied type group. The footer returns eligible paths with Select File or Select Files, or the displayed folder with Select Folder or Save here. Cancel, Escape and window close return no selection. The item count and disk usage footer are reserved for regular Files windows.
- With Files installed, the session prefers it for the desktop FileChooser portal, followed by KDE and GTK. Portal requests can select files or folders and supply named groups with MIME and filename patterns. Save requests can suggest a filename and require confirmation before returning an existing file for replacement. The caller writes the file. The desktop portal handles document access as usual.
- Reads `files`, `theme`, panel font settings and top-level `terminal` from the wm config file (same path rules and syntax as `## Config`, `stilra-config` reader). Unknown keys or bad values: warning on stderr, default kept. Config change: re-read and redraw, no restart. Colors use shared `theme` tokens. List filenames and drag action captions use the regular weight of the configured body face (Inter by default).

```
files {
    view             = list      # list | grid
    sort             = name      # name | size | modified | type; " desc" reverses
    # details-widths = 320 72 96 48 # Name Size Modified Type, logical pixels; omitted uses automatic widths
    # sidebar-width  = 240        # logical pixels, 160 to 480; omitted uses 240
    # double-click   = 500        # milliseconds, 200 to 2000; omitted uses GTK gtk-double-click-time, else 500
    folders-first    = yes
    hidden           = no
    list-size        = 42        # Details zoom: 34 | 38 | 42 | 52
    grid-size        = 192       # Grid zoom: 96 | 144 | 192 | 224
    single-click     = no
    thumbnails       = local     # local | all | none
    thumbnail-max    = 64MB      # larger files keep the type glyph
    thumbnail-pixels = 50MP
    thumbnail-cache  = 256MB     # disk cache cap, LRU
    terminal         = inherit   # inherit: wm terminal resolution; or a command line
    editor           = auto      # auto: installed TextEditor entries; or one desktop file ID such as code.desktop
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
    action open-code {             # custom menu action, listed by its ID in `menu`
        label   = Open in Code
        command = code --goto %f     # argv, no shell; %f path, %d folder, %n bare name (use -- before it), %% literal
    }
    menu {                           # optional; a list shows only these actions, in this order
        file       = open open-with edit open-code cut copy rename trash delete properties compress
        folder     = open terminal cut copy paste rename trash delete bookmark edit properties compress
        background = new-folder new-file paste terminal bookmark new-window hidden sort   # `none` hides every entry
    }
}
```

`menu` lists name actions, built in or a custom `action` ID (an action without a command or an unknown ID warns and is dropped; the command runs in the item folder with its path as one argument even with spaces): `open`, `open-with`, `edit`, `cut`, `copy`, `paste`, `rename`, `trash`, `delete`, `properties`, `compress`, `extract-here`, `extract-folder`, `flash`, `new-folder`, `new-file`, `terminal`, `bookmark`, `new-window`, `hidden` and `sort`. Names that do not apply to a menu are skipped, an unknown name or menu key warns and keeps the built-in menu, and separators follow each action's group with none above the first row. `programs.stilra.settings.files.menu.<menu>` takes the same names as a list. `edit` (Open in editor) appears by default in the file, folder and background menus, never in archive menus, and only when an editor is installed. It opens a file or folder, or the current folder from the background menu, through the editor's desktop entry, passing the path as one argument with no shell. `editor` names one desktop file ID and then the row opens it directly as Open in NAME. With `auto`, the visible `TextEditor` entries qualify, the `text/plain` default first: one editor opens directly, several make Open in editor a submenu that lists them. With none, the row is absent. Removed: the Keyboard shortcuts entry and F1 (a `shortcuts` key binding warns as an unknown action).

Use the header controls or Ctrl+1 and Ctrl+2 to switch between list and grid. The grid background menu offers sorting.

- In a regular Files window, press a mouse Back or Forward thumb button to move one step through that window's folder history. At either end, the button leaves the folder unchanged. Opening a different folder after going back discards the old forward history.

Files writes changes to the view, sort direction and column, hidden files, and both zoom levels when its last window closes. The next launch restores them. Zoom levels from older installations apply when the corresponding config key is omitted. Revealing a hidden item from an external request applies to that window only.

- Details shows modified times as `Today HH:MM` for the current local day and `6 Dec 2026` for other dates. The Modified column fits both forms at the default window size. Clicking Modified sorts by timestamp and clicking again reverses it.

- Grid rows keep the same spacing around artwork and captions at every zoom level. Columns use a 16-logical-pixel gutter and center the leftover space in the pane. Captions wrap to two lines and longer names end with an ellipsis. Selecting one item shows its name in the footer.
- Grid selection uses a subtle rounded backing behind the artwork and an accent pill behind the filename. Details uses a rounded soft fill across each selected row, including drag sources, with a radius of 8 logical pixels and a 4-logical-pixel inset from the list edges. Artwork and labels keep their regular appearance. A pointer press scales down the artwork. Release restores its size and fades in new selection over 150 ms. With animations disabled, selection appears instantly.
- In Details and Grid, drag from blank space to select every item the rectangle intersects. Shift adds to the prior selection and Ctrl toggles the intersected items. Release keeps the selection, including when the pointer leaves the item viewport during the drag. Escape or focus loss restores the prior selection. Drag from an item to move or copy files.
- A 1-logical-pixel outline in the separator color marks the sidebar's right edge from the heading row down to the footer rule and meets the heading rule. In Details view, Name, Size, Modified and Type headings are left-aligned and share one left inset within their respective columns. Each row’s text starts directly under its heading, including filenames and file sizes. Sorting shows a chevron and preserves text alignment. Rows have separators and full-width hover. Labels use Inter with system font fallback. Size and date use tabular digits.
- In Details view, folder Size shows recursive logical bytes in the same units as files. A background worker measures visible folders first, one folder at a time with up to four threads, without following symbolic links or entering other filesystems, and cancels work on navigation. Empty folders show 0 B. Sizes that are pending or could not be read stay blank. Size sorting keeps the configured folder grouping. Opening a folder never waits for measurement, for any sort key. While sorted by Size, the new listing appears as soon as the folder is read: folders with a remembered size take their size order, and the others show blank sizes after all sized ones and keep that place for the visit; their sizes fade in when measured without moving the row. Files remembers measured sizes of the last 32 visited folders in memory, so a revisit shows the size order at once; a remembered size is reused only while that subfolder's modified time is unchanged, and F5 or Ctrl+R measures again. Clicking the Size heading re-sorts the open list, which may move rows as totals arrive. A newly measured size fades in over 150 ms inside its fixed column, with no layout shift, and appears instantly when animations are disabled. Reload (F5 or Ctrl+R) and automatic rescans keep the previous view until the new listing is ready. Unchanged metadata does not re-sort the list.
- New folder (Ctrl+Shift+N) and New file ask for a name in the list, then create it in the current folder. New file makes an empty file with exactly the name typed, extension included, using exclusive creation: an existing item with that name is never replaced and Files reports the error. Escape cancels without creating anything. Undo removes the file only while it is still empty.
- Right-click empty space for New folder, New file, New window and Show hidden files, also available with Ctrl+N and Ctrl+H. The grid's empty-area menu also offers Sort by.
- Drag the sidebar's right edge to resize it live between 160 and 480 logical pixels. The pointer shows a horizontal resize cursor over the edge and during the drag, and the file list keeps at least 240 logical pixels in a narrow window. The width is shared with the picker and saved as `sidebar-width` on exit.
- Each Details heading ends in a thin divider stroke that strengthens on hover or drag and disappears when columns are too narrow to resize. Drag the right edge of any Details heading, including Type, to resize it live. The hand over sortable headings changes to a horizontal resize cursor on a divider and stays through the drag. Release over the same heading to sort. Divider drags leave the sort order in place. Widths carry across views and are saved on exit. In a narrow window columns fit the pane and restore their preferred widths when space returns. The native picker uses the same Details controls.
- Drive rows show the capacity bar and its text at the same left inset as the drive name, with 4 logical pixels of padding below the text. A narrow sidebar shows `N free` instead of ellipsizing `N free of Total`.
- A second left press on the same item or empty title area opens it or toggles maximize when it follows the first within the double-click interval. Files measures the interval between compositor button timestamps, not processing time, so a slow frame cannot lengthen or shorten it. The interval is `double-click`, else `gtk-double-click-time` from GTK 3 settings, else 500 ms; exactly the interval counts as a double click.
- The header groups Details and Grid in one control. Its selection highlight slides over 150 ms and switches instantly when animations are disabled.
- Ctrl+scroll, Ctrl+=, and Ctrl+- change item size. Ctrl+0 restores the default size for the current view. Grid icons use 48, 64, 96, or 128 logical pixels, with 96 as the default. Details rows use 34, 38, 42, or 52 logical pixels, with 42 as the default. Each view remembers its level across mode switches and after Files exits.
- Grid zoom scales cached previews immediately and replaces them as previews for the new size arrive.
- Breadcrumbs start with a home icon for the filesystem root. Muted chevrons sit midway between labels. The current folder has brighter regular-weight text. On hover, a neutral rounded fill centered on the glyph ink fades in over 100 ms and strengthens on press. Animations disabled makes hover instant. Accepted drops add an accent edge. When space runs short, an ellipsis replaces middle folders before the current name is shortened. Device capacity text uses the UI font.
- In the path field (Ctrl+L), Enter opens a path and Tab completes a directory name. Both expand leading `~` and `~user` and accept `$VAR` or `${VAR}` for `HOME`, `USER`, `PWD`, `TMPDIR`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME`, `XDG_STATE_HOME`, `XDG_RUNTIME_DIR`, and the eight standard XDG user directories. User directories use `$XDG_CONFIG_HOME/user-dirs.dirs` when no environment value is set. Unset XDG values use their standard defaults where defined. Unknown or malformed expansions stay literal and an invalid path shows the usual error. A successful visit shows the resolved breadcrumb.
- Devices lists the root filesystem, mounts under `/run/media`, `/media` and `/mnt`, and other mounted block-device roots, excluding `/boot`, `/efi` and loop devices. Bind mounts of a subtree, such as a read-only `/nix/store`, are not listed.
- Places, Bookmarks, and Devices start expanded and have disclosure arrows. Click a heading or press Enter with that heading focused to toggle it. Sections open and close over 100 ms when animations are enabled. Add bookmarks with Ctrl+D, a folder context menu, or by dragging a folder into Bookmarks.
- The sidebar shows the total number of items in the home Trash and supported Trash directories on mounted volumes. Empty and the sidebar's Empty Trash menu action appear while the count is above zero. Empty has a visible background at rest and fades to a stronger fill on hover over 80 ms when animations are enabled. Use Right from the focused Trash row to focus Empty, Left to return to the row, and Enter to activate it. The Trash view keeps its empty-state message when the count is zero. Empty asks once before permanently deleting the contents. The footer shows scan and deletion progress, and the count refreshes when the operation completes. A broken or missing trash record does not prevent deleting its payload.
- Empty Trash shows a left-aligned confirmation with Cancel focused first. The confirmation buttons fade on pointer hover over 80 ms. Hover changes instantly when animations are disabled.
- Delete inside Trash asks once, then permanently removes the selected items and their matching Trash records. Every item context menu offers Delete permanently beside Move to Trash, with Shift+Delete as its shortcut. The confirmation shows the selected item count. Deletion includes folder contents, refreshes the Trash count, and reports errors in Files.
- Drag selected items between Files and native Wayland clients using `text/uri-list`. A drag surface follows the pointer across windows and shows the grabbed item's thumbnail, AppImage icon or theme icon from the view. Multiple items add a neutral shadowed stack and accent count badge. Files outlines accepting folders, places, breadcrumbs and the empty area of the current folder. Hover a folder for one second to open it. Hover an edge of the file list to scroll.
- Files defaults to move within one volume and copy across volumes or from another client. Ctrl requests copy and Shift requests move. Ctrl+Shift makes symbolic links when dragging within a Files window. A cursor and drag badge show the action.
- Properties or Alt+Enter opens one transient dialog for the selection. Click the name or press F2 to rename a single item in place. The stem is selected, leaving the extension intact. Enter or leaving the field saves the name, and Escape cancels editing or dismisses the dialog. The window manager's close action also dismisses the dialog. General shows the type, size, location, timestamps, preview and link target when available. Long containing-folder paths truncate in the middle to keep the start and folder name visible. Open Containing Folder navigates Files and keeps Properties open. The default application for the file's MIME type is saved to the user's `mimeapps.list`.
- Properties shows logical and allocated size separately. Folder and selection totals update as a worker counts files and folders without following symbolic links. Stop scan keeps the partial totals. Multiple selected items show combined totals.
- Properties uses the embedded AppImage artwork shown in the grid when available. It reads the artwork without launching the AppImage and keeps the generic document icon when no artwork can be read.
- Permissions offers owner and group dropdowns that open below and match the width of their fields. Login accounts appear first, with a separate system section. Long lists support scrolling and search. Ownership changes use polkit when the local change is denied. Read, write and execute bits are shown by class, with mixed checkboxes for differing bits. Apply Permissions appears only for pending changes. Folder edits can include files and subfolders. Errors appear in the dialog.
- The Details tab appears only for a single regular file or when media metadata exists; folders and multiple selections show General, Permissions and Storage. Details shows only available image and media metadata. Regular files offer SHA-256 and MD5. Each checksum row shows its own calculate action, progress or result with a copy action. With no media, Checksums is the first section. Storage shows free and used space, filesystem, mount point, device, and drive when available.

- Double-click or Enter opens a regular file in its MIME default application from `mimeapps.list`. The item menu starts with Open with followed by the default application's name and icon. The adjacent Open With submenu lists other associated applications and Other application…, which opens the searchable chooser. Select Set as default before choosing an application to save it for that exact MIME type. When the exact type has no default, Files uses the first default found on its parent types from the shared MIME database `subclasses` files, then the implicit `text/plain` and `application/octet-stream` parents, most specific first. Entries for the exact type always rank before those of parents, and the Open With list appends parent-type applications after them. The same lookup serves every desktop caller that opens a document. With no default, Files opens the chooser, or extracts a supported archive. Executable files and AppImages run on double-click or Enter and start their item menu with Run. Run grants the owner execute permission on an AppImage with no execute bits and uses its containing folder as the working directory. File launches pass a new activation token when available and survive the Files process. Launch errors appear in the Files error dialog.
- The application chooser uses the context menu surface and app rows, with search and the Set as default switch above the results.
- Submenu rows in Files and panel menus open when the pointer rests on them for 250 ms (divided by `WM_TEST_TIME_SCALE`); a click opens at once. Resting on another row closes the open submenu after the same delay. A pointer moving toward the open submenu keeps it open while it stays inside the triangle between its previous position and the submenu's near edge, so crossing other rows on the way neither closes nor switches it. A hover-opened submenu leaves the keyboard with its parent until the pointer enters it; Right then focuses it, and Left, Escape or any other navigation key closes it. Right or Enter on a submenu row opens it with its first enabled row focused, and Left or Escape closes it and keeps the parent. Reduced motion changes none of this.
- A Files context menu highlights a row only under the pointer or after a key moves focus; a menu opened with the pointer starts with no row highlighted, and the gaps at separators highlight nothing.

- List and grid views show the embedded `.DirIcon` or an application icon under `usr/share/icons` for type 2 SquashFS AppImages. Files reads the icon with `unsquashfs` and uses the thumbnail policy and cache. The thumbnail byte limit applies to the icon data. An unavailable preview uses the generic executable icon.

`WM_FILES_TRACE=1`: trace lines on stderr, one per event.

| Line | When |
| --- | --- |
| `files-ready` | first frame presented |
| `files-trash label=Trash (<count>)` | sidebar places updated |
| `files-listed n=<entries>` | listing of the shown folder complete |
| `files-update n=<changes>` | coalesced inotify changes applied (at most one per frame) |
| `files-op-done kind=<copy\|move\|link\|trash\|empty-trash\|delete\|rename\|new-folder\|new-file\|undo\|redo\|extract\|compress> status=<ok\|error\|cancel>` | operation job finished |
| `files-archiver <ok\|missing>` | archiver looked up (loader lane) at start and on config change |
| `files-compress-dialog` | archive name and format dialog opened |
| `files-menu-ready width=<w> height=<h> child=<bool> open=<label>` | context popup configured; `open` is the default-application row label, empty when none |
| `files-free mount=<path> free=<bytes>` | statvfs result applied |
| `files-thumbnail hit=<0\|1> ns=<duration>` | tile result applied, with elapsed loader time |
| `files-thumbnails-filled ns=<duration>` | visible thumbnail work complete and last damaged frame presented |
| `files-thumbnails-flushed` | loader finished the cache flush |
| `files-idle timers=<armed>` | main loop blocks |

### Image Viewer

- With Image Viewer installed and discoverable, double-click or Enter opens a supported image in an embedded viewer if the image has no configured MIME default and Image Viewer is associated with its MIME type. An explicit default still opens its application. Escape closes the viewer and returns to the same selection and scroll position.
- Search for Image Viewer in Seek to launch it. With Files installed, the standalone viewer starts with its single-file picker filtered to supported images. Open an image by path to use the standalone viewer without Files. Arrow keys and scrolling browse supported neighbors in directory order, using the current Files view order when embedded.
- In both viewers, Next wraps from the last image to the first, including when clicking the right arrow. Previous stops at the first image. Both navigation arrows are disabled for a single image.
- A new image replaces the current one only after it is decoded, so the stage never blanks or resizes. With `image-viewer { transition = slide }` (default) the image shown on opening slides in from the right over the empty stage, Next slides the new image in from the right while the old one leaves left, Previous mirrors it, and a wrap from the last image to the first also enters from the right. Motion is clipped to the stage and takes 220 ms. Navigating back to the image being replaced reverses the slide from its current position. Navigation while an image is still decoding drops that image. Navigation during a slide finishes it, then slides in the latest target. `fade` crossfades over the same time and `none` swaps at once. Disabled animations (`animations = off`) swap at once. The setting applies to the standalone viewer and the one embedded in Files. Files reads it, and `animations`, from the config it was started with (including an explicit `--config`) and applies changes to the next image it opens, without a restart.

## Backends

- `--backend headless [--size WxH]`: renders to memory; input via `zwp_virtual_keyboard_v1`. Used by agents, tests, benchmarks.
- `--renderer software|vulkan|auto` defaults to auto. On KMS, auto opens Vulkan at the output size and logs the cause if initialization falls back to software. Headless and nested auto use software. A hardware KMS dry run reports the selected renderer. Explicit Vulkan renders headless SDR and HDR outputs and falls back per frame for direct frames, captures requiring hidden-surface underlays and diagnostic overlays. Tuned SDR keeps an untuned scene attachment for capture. A fragment shader converts damage using brightness, night temperature, display primaries, vividness and the ICC channel response. HDR output: the SDR scene composes as on software, a light pass converts damage to output light (RGBA16F) with output-path HDR surfaces drawn from their native images and blended in light, and an encode pass writes ten-bit PQ codes; dumps read those, within one code of software (two with blur). Blur, frost and blur regions run on the GPU: backdrops are rebuilt from the surfaces below (as in software) and match software within two levels. Screencopy and portal output captures copy the scene into reusable host staging on the frame submission. HDR captures also copy the PQ image. The render fence gates publication of damaged pixels. Dumps transfer through staging. `WM_VK_RENDER_NODE` selects a render-node path or `0` for lavapipe.
- Device lost: a failed frame submit or draw, a frame fence that reports `VK_ERROR_DEVICE_LOST` when it signals, or a lost dma-buf import drops the Vulkan renderer: wm logs `Vulkan device lost: <cause>` once with `category=renderer renderer=software`, traces `gpu-device-lost`, frees every Vulkan object, completes the frame in flight as presented, and repaints the whole output in software in the same loop turn. Every surface keeps its pixels (shm and CPU-mappable dma-bufs always hold them; sampled GPU dma-bufs are copied back through the copier, until that lands they show their previous pixels, a failed copy shows black as `dmabuf-copy-failed`). A copy that reports a lost device re-advertises dma-buf feedback with linear modifiers only. Capture and screen sharing read the software frame and continue. Surfaces that map while Vulkan may return keep their own pixels. `--gpu-retry COUNT[:SECONDS]` (default `1:5`; `0` never retries; `WM_TEST_TIME_SCALE` divides the delay) reopens Vulkan after the delay: wm logs `gpu: Vulkan restored`, traces `gpu-restored`, re-advertises the copier's modifiers and repaints on Vulkan; a failed retry waits again while retries remain. Test hook: `WM_TEST_DEVICE_LOST=<submit|fence|import|copy>:<file>` fails that point once, as a lost device, the first time it is reached while `<file>` exists (the file is removed). With `WM_TEST_DEVICE_LOST_EVENTS=<socket>`, wm sends private `gpu-device-lost` and `gpu-restored` datagrams after completing the corresponding renderer transition.
- `--planes default[,overlays=N][,cursor=off|SIZE][,primary=FMT+FMT][,noscale][,tiled]` (headless only): plane planner against fake caps. Default: primary and 1 overlay take LINEAR XR24/AR24/XR30/AR30 (overlay also NV12/P010 with limited-range BT.601, scaling), 64x64 AR24 cursor plane, at most 4 overlays; `tiled`: planes take every modifier of those formats. Per frame, top down: an opaque plain layer covering the output goes to primary scanout when nothing composed is above it, the primary accepts its format and the cursor is on its plane; else composed, layers below hidden. Other opaque plain layers with no composed content above them take free overlays. Translucent layers, effects (cover the output), colour mismatch, inverted buffers, colour representation, banner: composed. The direct path presents only the planned primary surface. Overlays are ordered by zpos; a lower layer takes a lower plane. A (plane, format, modifier) refused at import or test is never planned on that plane again.
- `--kms-fake default|reject=PLANE:FOURCC[:MOD],noimport=FOURCC` (with `--planes`): runs KMS scanout against a fake device. Overlay and cursor planes then take dma-bufs only. Traces each changed request (`kms`), each TEST_ONLY (`kms-test`) and each refusal (`kms-reject`). With `--renderer vulkan`, composed frames render into GPU scanout targets: three exported images (XR30 for HDR, XR24 or AR24 for SDR; modifier from the primary plane's formats intersected with Vulkan export support, any with `--planes tiled`), imported as framebuffers (`kms-gpu-targets <FOURCC>:<MOD> 3`) and shown on the primary plane with the render sync_file as `IN_FENCE_FD` (`kms primary=gpu`), no CPU wait. Images rotate; one frees when the flip after it completes. Each frame repaints its own damage plus what its image missed since last rendered. A failed modifier match, import or TEST_ONLY (`kms-gpu-targets off: <reason>`) or a lost device keeps composed frames on the dumb buffer; a restored renderer makes new targets. KMS with Vulkan uses the same primary targets after the initial modeset. Frame callbacks and presentation feedback follow the KMS flip or vblank. A software cursor keeps composition on the dumb buffer.
- `--scanout auto|off` (KMS, default off until the [hardware run](hardware-test.md#direct-scanout-unverified-on-hardware)): plans planes from device caps (IN_FORMATS, zpos above primary, cursor size cap). Client dma-bufs scan out as cached framebuffers with their acquire fence as `IN_FENCE_FD`. A dma-buf planned for a plane (primary or overlay) latches without a CPU fence wait and is not copied; a GPU (non-mappable) dma-buf also skips the Vulkan copier, and may map a surface that way. Its pixels are copied only when composition, a refused plane or a frame dump needs them: CPU-mappable buffers on the CPU, GPU buffers by an asynchronous Vulkan import that waits on the fence on the device (until it lands the surface shows its previous pixels or black; frame dumps wait for it). Unmapping or closing a scanned-out surface copies nothing. Composition skips surfaces on overlay planes and damage inside an opaque overlay. Other dma-bufs wait for their fence before the commit applies. A changed layout is checked with TEST_ONLY; a refusal blacklists the lowest overlay, then the primary, and the frame composes. Shm on the primary plane keeps the copy path. While a client buffer is on the primary plane nothing is composed; captures keep composition. With `--dry-run` it prints the plane model.
- Headless reads `WM_TEST_TIME_SCALE` once at startup (positive integer divisor, default 1). Scales shortcut notices, shutdown deadline, stall watchdog, autostart delays and screen sharing timeouts (see Screen sharing). Frame pacing uses real time.
- `--backend kms` takes control of the calling process’s local logind seat, leases DRM and evdev descriptors, and presents on one connected output. A completed page flip disarms the ten-second startup deadline. Pause suspends device use and resume accepts replacement descriptors. Fatal display errors end the session. `--dry-run` still reports the plan. Add `--kms-snapshot DIR` for device-free planning.
- KMS HDR scanout (hardware unverified): each connector decides: `output NAME { hdr = yes|no }`, else `--hdr on|off`, else automatic (HDR when the EDID reports PQ static metadata type 1 and the connector has `HDR_OUTPUT_METADATA`, `Colorspace` BT2020_RGB, `max bpc` 10 and an XR30 primary format). Automatic SDR is logged at info with the reason; an explicit request that falls back logs a warning with the reason. The startup log names the committed values (`HDR on: HDR_OUTPUT_METADATA=blob(..), Colorspace: old -> new, max bpc: old -> 10`) and a rejected modeset logs `HDR modeset rejected`. `--dry-run --hdr on` reports PQ/BT.2020 XR30 properties, previous values and SDR fallback reasons. Live scanout converts directly into XR30 buffers, supports VRR, and retries in SDR if the HDR modeset fails. VT release and exit restore the saved connector values.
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

See [performance architecture](coding-guidance.md#architecture).

## Linux DMA-BUF

`zwp_linux_dmabuf_v1` v4 default and surface feedback advertise LINEAR XR24, AR24, XB24, AB24, XR30 and AR30, plus LINEAR Y'CbCr NV12, P010, YUYV and YU12. Y'CbCr buffers must be even-sized; every such buffer is accepted, upright or inverted, system or GPU memory, planes in one dma-buf or one per plane. With a Vulkan copy device the feedback also lists the tiled modifiers that device can import as transfer sources for those formats, including with the software renderer. The main and tranche device use the render node device number, or zero without a render node. Each client may hold 256 imported plane descriptors.
The software renderer waits for the writer’s sync_file on epoll and brackets mapped udmabuf reads with DMA_BUF_IOCTL_SYNC. The first dma-buf feedback request opens the Vulkan copier so EGL clients can allocate with its supported transfer-source modifiers from the start. Clients that skip feedback open the copier when they create buffer parameters. If the copy device cannot open, both renderers can read a CPU-mappable packed LINEAR dma-buf using its offset and stride, after waiting for its writer and bracketing the read with DMA_BUF_IOCTL_SYNC. GPU copies transfer the full image and update damaged software pixels. An unchanged, undamaged reattach reuses the retained image. Copies wait on epoll and apply in surface commit order. Failed copies render opaque black and trace `dmabuf-copy-failed <surface>`. Release follows presentation of the replacing frame. Under `--renderer vulkan` the copier opens at startup, and an 8-bit GPU buffer no larger than the output, not inverted, is imported once per wl_buffer as a sampled image and drawn in place: no copy, the commit applies in order without waiting, the frame waits for the writer's sync_file on the GPU and becomes the buffer's implicit read fence. First import traces `dmabuf-gpu-texture <surface>`; a failed import traces `dmabuf-gpu-texture-failed <surface>` and that buffer keeps the copier. While a software frame composes, commits take the copier.

Commits to role-less surfaces release their dma-bufs once any cursor pixel copy finishes, even if the client keeps the buffer attached. A new subsurface starts above its parent and siblings regardless of wl_surface creation order. Saved pixels from a prior role-less commit become visible with the parent and receive frame callbacks.

Vulkan samples buffers at native size when the fractional fullscreen viewport rounds past the output. Composition clips the extra pixels at the output edge.

Vulkan samples cropped or scaled 8-bit RGB DMA-BUF viewports in the scene pass when the modifier supports sampling and the buffer transform is normal. Damage maps to the physical destination including the sampling footprint.

### Explicit sync

`wp_linux_drm_syncobj_manager_v1` v1 is advertised only when a render node (`/dev/dri/renderD*`, first in name order) supports timeline syncobjs. Errors per spec: `surface_exists`, `invalid_timeline` (fd not a syncobj), `no_surface`, `unsupported_buffer` (not a dma-buf), `no_buffer`, `no_acquire_point`, `no_release_point`, `conflicting_points` (same timeline object, acquire ≥ release). Points are double-buffered; a synchronized subsurface caches them with its buffer. While the syncobj object lives, buffers with points ignore implicit fences:
- Acquire point signaled: the commit applies as without a fence.
- Fence submitted, not signaled: a commit latched for a KMS plane passes it as `IN_FENCE_FD`; a GPU buffer Vulkan samples in place waits for it on the GPU; both apply at once. The fence is also added to the dma-buf's implicit fences, so a later copier import waits for it. Other commits wait for it on epoll.
- No fence submitted yet: the commit waits on epoll for the point to signal (syncobj eventfd), traced `syncobj-wait <surface>`; later commits queue behind it.
- Release point: signaled once wm no longer holds the buffer (not shown, queued, cached by a subsurface, read by a copy or retired by an unfinished frame), where `wl_buffer.release` would be sent; after the buffer's pending implicit read fences (a Vulkan frame) when there are any. A cached subsurface commit replaced before it applied signals its release point at once. `wl_buffer.release` is still sent.

## Color management

`wp_color_manager_v1` version 1 accepts named parametric descriptions with perceptual intent. Surface commits apply color state, including synchronized subsurface commits. Unset and XWayland surfaces use SDR sRGB. Preferred descriptions follow the output, initially SDR sRGB.

Relative RGB surface colors map their reference white to the output reference white on SDR and HDR outputs. PQ and HLG retain their luminance mapping. Explicit mastering and content light levels retain their declared luminances.

On SDR outputs, Vulkan samples GPU-only packed 8-bit RGB dma-bufs in place when the surface uses sRGB primaries and gamma 2.2 and needs no tone mapping. HDR output, window captures that read surface pixels and descriptions that need gamut or tone mapping use the copier for these color-managed surfaces.

`output { icc = PATH }` reads an ICC v2/v4 RGB display profile at startup and on config reload. Paths expand `~`. Matrix/TRC profiles use the measured primaries and white balance. SDR also applies the per-channel response relative to gamma 2.2. HDR keeps the PQ transfer.

LUT profiles use the complete three-channel `B2A0` transform when present, or a numerical inverse of `A2B0`. Supported tags are `mft1`, `mft2`, `mAB` and `mBA` with XYZ or Lab PCS. The compositor precomputes a 17×17×17 RGB grid when the profile changes. Software interpolates the grid on damaged pixels, and Vulkan uploads the same grid for its output pass. SDR samples the grid after output tuning. HDR uses output peak as the grid's reference and removes the SDR primary ramps before encoding PQ. LUT profiles require composition. An unreadable or unsupported ICC file, or a display gamut narrower than sRGB, logs a rejection and leaves ICC correction off. Nested HDR software composition uses XR30 shared buffers when the host advertises them and accepts the PQ color description.

`wp_color_representation_manager_v1` tracks alpha, coefficients, range, and chroma location on surface commits, including synchronized subsurfaces.
Defaults are premultiplied-electrical, identity, full range, and unset chroma location. Coefficients and chroma location are `pixel_format` errors at commit on RGB buffers.
A Y'CbCr dma-buf is converted to electrical RGB with the committed matrix (BT.601, BT.709, BT.2020), range (full, limited) and chroma location (types 0-5; unset: type 0). Chroma is upsampled bilinearly at that location. Identity (unset) guesses limited-range BT.601 for buffers up to 719 rows and BT.709 above. 8-bit formats decode to XRGB8888, P010 to ten-bit XRGB2101010, so a surface color description applies as for packed 10-bit. Changing the representation redraws the whole surface at that commit, with or without a new buffer. System memory decodes on the CPU at import. The Vulkan renderer samples GPU memory in place through a sampler conversion (types 4–5 reconstruct chroma one luma row below the even sample, using a separate luma lookup). Otherwise the device copies the planes to host memory and the CPU decodes the copy; without a device the surface shows black. Opaque, upright NV12 and P010 with type 0 siting may take an overlay when its format, modifier, active COLOR_ENCODING and COLOR_RANGE match. Other Y'CbCr buffers compose.

## Screen sharing

Scripted portal selection, synthetic streams and the test override for direct capture policy require the headless harness marker at `/etc/stilra/headless-fixtures`. Production packages do not install this marker.

See [decision 0004](decisions/0004-screen-sharing.md).

- The screenshare picker opens on an app's ScreenCast portal request. The separate Screenshot portal API supports interactive and non-interactive captures.
- The picker shows the requesting app in its title and offers the allowed source types. Window and display previews fit their entire source and show size, color and workspace details on hover where available. Windows on the current workspace come first.
- The dialog grows to show up to three complete rows with three columns on standard outputs and four on wide outputs. If the rows cannot fit, thumbnails shrink together and the dialog narrows around the grid. The header and actions stay fixed. Longer grids scroll by whole rows, and moving the selection with the arrow keys keeps its outline in view.
- At seven or more windows, a filter field appears. Typing focuses and filters it, arrows select a result, and Enter shares it. Cancel dismisses the picker.
- Options opens upward from the footer. Its left edge and trigger align with the tile grid, and its row labels align with the tile captions. Row focus rings appear during keyboard navigation. Options holds cursor visibility, frame rate, resize behavior or stream size, source switching, and the available remember choices.
- The panel shows LIVE for ongoing screen shares. Direct capture counts as sharing once it requests another frame after its first delivery. The screenshot editor, portal Screenshot and one-shot screencopy leave the indicator off.

- Capture ring: each live portal output, crop or toplevel share and each ongoing ext-image-copy-capture toplevel session draws a four-physical-pixel inset ring on the display. The `rec` token colors bands of 2 px and 1 px around a 1 px `share-separator`. Square corners keep the window's focus outline outside the ring. The ring follows moves, resizes and workspace transitions, disappears when the source leaves view, and is hidden when paused, private, closed, stopped or locked. Captures read the scene beneath the ring, including screenshots and other concurrent streams.

The picker lists outputs by name and windows from every workspace. Region mode requires at least 64 × 64 logical pixels and can pin a crop to a window. The picker can hide the requested cursor. Direct capture consent identifies the requesting process and offers Deny or a per-request, per-session or persistent grant. Deny starts focused. The LIVE chip opens Sharing, with a red status dot and red Stop actions for individual sessions, viewers and all shares. Saved permissions opens its own page with revocation and a return button. Both headings line up with the LIVE chip when the page fits beside it. Tab and the vertical arrows move between actions, Enter activates the focused action and Escape dismisses the popover. PickColor opens a magnifying loupe with a hex readout.

Private mode, a closed source and pause show placeholder frames in that precedence order. Exclusions apply to streams, thumbnails and screenshots.

### Configuration

`screenshare { }` in the shared config:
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
- `hide-notifications`: while any LIVE capture session exists, wm hides surfaces in the `notifications` layer namespace and the Stilra daemon pauses toast display and expiry. After the last session ends, still-open toasts return with their remaining display time. Reload applies this setting immediately. The session lock also hides notifications and pauses eligible toasts.
- `remember`: `never` hides the picker's Remember control; persist_mode is always 0.
- `keepalive`: the portal resends the last buffer after this long without a frame. Default `off`.
- `exclude [preset] { }`: any number. Exactly one match key: `app-id`, `title` or `layer` (layer-shell namespace); `*` at either end; case-sensitive. Double quotes around the value are dropped and keep a `#` in it from starting a comment. `mode = mask` (default, solid fill) or `blur` (cosmetic frost; `app-id` rules only, else an error). Presets take no match key and only `mode = mask`: `password-managers` (app ids `org.keepassxc.KeePassXC`, `com.bitwarden.desktop`, `Bitwarden`, `1Password`, `org.gnome.World.Secrets`), `notifications` (layer namespace `notifications` and panel toasts). The rule name shown in the picker is the preset name or the match value.

### Restore data

A persistent grant saves a source and its options under the requesting app's identity. The portal returns restore data as `("wm", 2, v)` with a `grant` ID and an optional `label`. A later request can skip the picker when that app presents a valid grant ID. Revoking the grant removes that shortcut.

## Scale

- `output { scale = 1 | 1.25 | 1.5 | 2 | ... }`: multiple of 1/120 from 0.5 to 4; other values are errors. Default is the host scale when nested, or 1 otherwise; scale 1 changes nothing. `output NAME { scale }` wins for that output.
- Each surface uses the scale of the output its window overlaps most (no overlap: its workspace's output; layer surfaces: their output; subsurfaces and popups: their root). Its buffers are placed, its configure sizes sent and its border drawn at that scale; moving onto an output with another scale resends the preferred scale, rebuilds the resampled image and reconfigures.
- Logical units (physical / scale): gaps, configure sizes, popups and positioners, subsurface offsets, layer shell (sizes, margins, exclusive zone), Wayland pointer coordinates. Physical pixels: tiling, buffers, render, damage, capture, frame dumps; window borders are 2 logical px (`scale/border.rs`). Conversions live in one module (`scale.rs`): positions and rect edges `round(v * scale)`, sizes `round(size * scale)`, physical to logical `round(v / scale)` (output size too).
- `wl_output.scale`: ceil(scale). `wl_output.mode`: physical size. `zxdg_output_manager_v1` v3: each output’s logical position and size, then `wl_output.done`.
- `wl_surface.set_buffer_scale` (≥ 1, else `invalid_scale`) and `set_buffer_transform` (else `invalid_transform`) apply on commit. Surface size: buffer size, rotated by the transform, divided by the buffer scale; a viewport overrides it.
- `wp_viewporter`: `set_source` crops (wl_fixed rect in surface-scaled buffer coordinates; all -1 unsets; other negatives `bad_value`); `set_destination` sets the surface size (-1,-1 unsets; other non-positive `bad_value`). Source without destination: size = source size, `bad_size` if not whole. Source outside the buffer at commit: `out_of_buffer`. Requests after the surface died: `no_surface`. Second viewport per surface: `viewport_exists`.
- A viewport commit can change the crop or destination of a retained resampled buffer without attaching it again.
- `wp_fractional_scale_manager_v1`: `preferred_scale` = surface scale × 120 on creation and on change. Second object per surface: `fractional_scale_exists`. `wl_compositor` v6: `wl_surface.preferred_buffer_scale` = ceil(surface scale) on creation and on change; `wl_surface.offset` and attach offsets are ignored.
- Drawing: a surface fills its logical rect × scale. If the (cropped) buffer has exactly that physical size and no transform, pixels copy 1:1 (fractional client with viewport, integer client with buffer scale = scale, scale 1). Else the compositor scales: bilinear on Vulkan, the software resample kernels on software. Direct scanout and direct present take only 1:1 buffers covering the output, so a fullscreen game at native size keeps them.
- Own clients (`panel`, `wm-wallpaper`, `wm-portal` picker, region, loupe and consent overlays) render at the exact scale: `stilra-wlclient` binds `wp_fractional_scale_manager_v1` and `wp_viewporter` when offered, draws buffers of `round(logical * preferred_scale / 120)` per axis (`stilra-scale`: same rounding as the compositor) and sets the viewport destination to the logical size. A preferred-scale change repaints the surface. Without either protocol: integer buffer scale (`ceil`, from `wl_output.scale` where the app tracks outputs; the portal overlays stay at 1). Layout, hit testing, damage, regions and pointer coordinates stay logical; `stilra-ui` paints at the scale (fonts `round(px * scale)`, icons looked up at the scaled size, line and ring widths, edges rounded so touching rects touch).
- `wm-calibrate` draws its fullscreen patterns into physical-sized buffers at the preferred scale and uses a viewport to keep the surface at its configured logical size. Scale changes repaint the current pattern.
- XWayland uses one scale across the packed canvas. In `native` mode (default), it sees each output at scale 1 in canvas pixels. The X root, window geometry, configure events and pointer coordinates use those pixels, and buffers draw 1:1. In `upscale` mode, the compositor divides the canvas by the primary output's scale for X coordinates and scales X buffers by that same factor. Output focus does not change it. Reload applies the mode live.
- The XWayland manager owns `_XSETTINGS_S0`. In native mode it publishes `Xft/DPI` at 96 × the primary output scale in 1/1024 DPI units, `Gdk/WindowScalingFactor` at that scale rounded down (minimum 1), and `Gdk/UnscaledDPI` at DPI divided by that factor. `Gtk/CursorThemeName` uses `XCURSOR_THEME` (default `Sunity-cursors`) and `Gtk/CursorThemeSize` uses `XCURSOR_SIZE` (default 24) × the same scale, rounded to the nearest pixel. In upscale mode the settings use scale 1. Root `RESOURCE_MANAGER` also carries `Xft.dpi`, `Xcursor.theme` and `Xcursor.size`. The manager republishes when the settings scale changes. X cursor surfaces use the X root coordinate conversion.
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
- `output NAME { enabled = yes|no, scale, position = X,Y, mode = WxH[@Hz], hdr = yes|no, vrr = off|on|auto, transform }`: one output; unknown keys are errors. Named HDR switches override `--hdr` on headless, nested and KMS outputs with HDR support (KMS without either: automatic). HDR conversion covers HDR output rectangles; SDR outputs keep SDR color. Mixed headless dumps use a ten-bit PPM range, with SDR codes scaled to that range.
- `output NAME { enabled = no }`: output off. Its workspaces stay with their windows, hidden, reachable with `Mod+N`; its layer surfaces move to the primary output. Re-enabled, it shows the lowest workspace no output shows. One output always stays.
- Headless startup uses the configured named mode when provided. Each headless output paces frame callbacks on its own monotonic grid at the configured refresh rate. Vulkan render completion uses a shared canvas fence. Damage uses displayed canvas coordinates. Frame callbacks and presentation use the output with the largest surface overlap. Nested multi-output opens one resizable host window per output, uses software buffers, and paces each window on its own host frame callbacks. It sends XR30 to hosts that support XR30 shared buffers and BT.2020/PQ descriptions.
- KMS snapshots can supply a `connectors` file with one line per connected connector: `NAME CRTC_MASK MODE [MODE ...]`. The mask uses hexadecimal CRTC index bits, and modes use `WxH@Hz` in preference order. The planner assigns compatible CRTCs and uses each named mode and logical position.
- KMS rotation is planned only in `--dry-run`. The plan uses primary-plane rotation when supported and composition otherwise. A saved `properties` file can describe the plane bitmask with `rotation ID CURRENT rotate-0=0 rotate-90=1 rotate-180=2 rotate-270=3 reflect-x=4`.
- Output capture selects the named output (portal) or the requested `wl_output` (wlr-screencopy and ext-image-capture). Regions use output-local logical coordinates and are converted at that output's scale. Captures read the composed canvas crop in the output's displayed orientation and report only damage inside that crop, in buffer coordinates. Direct sessions stop if the selected output is removed or its canvas rectangle changes.
- Portal streams and thumbnails use displayed orientation too. Picker topology reports the native output transform, and ext-image-copy-capture reports `normal` for the upright pixels it delivers.

On KMS devices that lack standalone vblank events, a regular page flip delivers pending frame callbacks and presentation feedback even when the frame has no new damage.

## Tearing control

`wp_tearing_control_v1` defaults to vsync. A hint change or control destruction (reset to vsync) takes effect on surface commit. With `allow-tearing = on`, only the fullscreen surface supplying a direct frame can request an async flip. Headless and nested trace the chosen policy. KMS uses synchronized modesets and retries a rejected async page flip synchronously. A successful retry disables async for that output session.

## Screenshots

- The desktop portal asks Grant or Deny for an app's first noninteractive screenshot. The portal frontend stores the decision for that app.

- Print opens the optional `screenshot` client with a frozen copy of each output. The mapped overlay receives pointer focus without requiring motion. Drag a Region, choose Window and click a window, or choose Fullscreen to capture the output with the controls. The editing controls appear on the same screen when the target is ready. Region handles resize the selection. The overlay shows capture dimensions in pixels.
- While the overlay is mapped it takes precedence over every other client: xdg_popup grabs end with `popup_done`, window move and resize grabs break, the pointer enters it even with a button held elsewhere, xdg-activation requests and X11 `_NET_ACTIVE_WINDOW` requests only mark the requester urgent, and fullscreen windows stay below it. Its first press always reaches it.
- Options offers a delay of none, three seconds or five seconds, a switch to include the cursor, and a Save location folder picker. Save location sets the destination for this session. Delay and cursor settings apply when acquiring the next target. A delayed capture or cursor capture hides the overlay and takes a fresh still.
- Arrow keys move the crop by one logical pixel. Shift+Right or Shift+Down grow it from the top left. Shift+Left or Shift+Up shrink it. Start a new drag to select a different output.
- The editor toolbar offers Select, Crop, rectangle, ellipse, arrow, freehand pen, highlighter, text, blur and pixelate. Text starts at the clicked point. The contextual popover adjusts color and width or effect strength. Click an annotation with Select to change its style. Undo and Redo, or Ctrl+Z and Ctrl+Shift+Z, step through annotation edits. Export clips annotations to the crop.
- Copy or Ctrl+C puts `image/png` on the clipboard and closes the overlay. The clipboard owner stays alive until the selection is replaced or the Wayland session ends. A single Save click, Ctrl+S or Enter saves a PNG to the chosen folder and closes the overlay. The default `~/Pictures/Screenshots` follows the XDG Pictures setting. The Save chevron, Save As in the Save context menu, and Ctrl+Shift+S open Files directly at the destination or its nearest existing parent. Save here writes to the displayed folder. Cancel returns to the same capture. Save location uses the same Files picker with Select Folder. Without Files, destination browsing is disabled and Save uses the default destination. A successful save sends a notification. A failed save shows an error and keeps the capture and edits. Escape closes the open menu, popover or picker, then cancels editing.
- Shift+Print saves the output under the pointer without opening the editor. Both bindings do nothing if the `screenshot` binary is absent. They do not invoke the portal.

## Cursor shape

Enabled actions use the pointing hand over their full hit area. Text editing, drag handles, active grabs, region selection and resize dividers use the cursor for that interaction. Compositor modifier move and resize grabs show the grab or resize cursor until release or cancellation.

`wp_cursor_shape_manager_v1` v2. `set_shape` from the client owning the surface under the pointer changes the cursor; from other clients it is ignored. Unknown shape values: protocol error `invalid_shape`. The `default` pointer loads at startup. Other shapes load on first use. The theme comes from `XCURSOR_THEME` (default `Sunity-cursors`, dark Sunity by alvatip), size nearest `XCURSOR_SIZE` (default 24), search path `XCURSOR_PATH` or `$XDG_DATA_HOME/icons`, `~/.icons`, `$XDG_DATA_DIRS/icons`, `/usr/share/pixmaps`; `Inherits=` followed up to 8 deep. File name: the CSS name, then legacy X11 names. Missing shape: built-in arrow (10x20 at scale 1, hotspot at the tip). Images and misses are cached per shape at the current output scale. `stilra-session` exports the theme and size to the compositor, D-Bus activation and systemd user services. Pointer leaving a surface, or its surface dying, resets to `default`. KMS shows the image on the cursor plane (switching buffers on change) or blends it in software; 10-bit outputs keep the arrow. Nested forwards the shape to the host's `wp_cursor_shape_v1`. Capture embeds the shown image, hotspot included. Trace: `cursor-shape <name> size=<w>x<h> hotspot=<x>,<y>` per change.

`wl_pointer.set_cursor` from the client under the pointer shows that surface as the cursor (`handlers/seat/cursor_surface.rs`): shm buffers and dma-bufs (AR24, XR24) up to 512x512, buffer scale honored, hotspot in surface units. A role-less surface keeps the pixels of its last supported buffer, so the request may come before or after the commit; a later commit of the shown surface updates the pointer (software, nested overlay and KMS cursor plane read the same image and generation; plane buffers have the device cursor size, `DRM_CAP_CURSOR_WIDTH` x `DRM_CAP_CURSOR_HEIGHT`, 64x64 without the capability; an image larger than that leaves the plane for the software cursor until a smaller one shows; headless `--planes` keeps the same rule against the cursor plane size). The KMS sprite origin is the current pointer position minus the shown image’s hotspot, including when a smaller image returns to the plane or the default arrow replaces a client cursor. Null surface: the cursor is hidden. The next `set_shape`, the pointer leaving the surface or the client's surface dying resets to the theme. GPU-only dma-bufs use the asynchronous Vulkan copier before the cursor commit applies. Unreadable buffers, 10-bit and other formats are not shown. Capture embeds the image. Trace: `cursor-surface size=<w>x<h> hotspot=<x>,<y> pixel=<argb hex>` (sprite in output pixels, pixel under the hotspot) per change.

## Input devices

Mice, touchpads and touchscreens (`libs/platform/input`, `input/input_devices/`) are decoded by wm from evdev records. Keyboards keep their own key path. Split motion, wheel and mouse-button nodes use the same pointer options as a mouse, including nodes shared with a keyboard. Absolute mice map their axis ranges to the output. High-resolution wheel events take precedence over legacy detents on the same axis in one report.

Relative axes with a left mouse button identify a mouse even when its node advertises keyboard keys. Consumer control keys use the keyboard path. KMS requires a typing keyboard for emergency exit and reports the pointer, keyboard and touch roles of each opened node.

`input <pattern> { ... }` blocks set options for devices whose name matches (lowercase wildcard `*` at either end, no spaces; later blocks win). Keys: `accel = flat|adaptive`, `speed = -1..1`, `natural-scroll`, `tap`, `left-handed`, `disable-while-typing` (yes/no), `scroll-method = two-finger|edge|on-button-down|none`, `repeat-rate = 1..200`, `repeat-delay = 50..5000` (seat keyboard; last block setting them wins). Defaults: mice flat, no accel change, wheel only; touchpads adaptive, tap on, two-finger scroll, typing protection on. Changes apply live on reload, including `repeat_info` to bound keyboards. Left-handed swaps left and right buttons of that device. Relative pointer events report motion in logical units across output scales, including while locked or at an output edge. Decoders supply separate accelerated and pre-acceleration deltas. Absolute backends derive both deltas from consecutive positions.

Touchpad: a tap (touch under 200 ms, travel under 2 mm) clicks left, two fingers right, three middle. With `click-method = clickfinger` (default), a physical click picks the button by finger count. With `button-areas`, a contact in the bottom 12% on the right half gives a right click; other contacts give a left click. `thumb-detection = yes` ignores contacts starting in the bottom 12% for motion, gestures and taps, while keeping them eligible for button areas. `tap-drag = yes` presses the primary button when a finger returns within 200 ms of a primary tap and releases it on lift. With `drag-lock = yes`, lift keeps the button held so a new stroke can continue the drag. A stationary tap or physical click ends the lock. These three options default to no. Two fingers scroll (`axis_source finger`, `axis_stop` at the end), natural scroll inverts. `edge`: one finger starting in the right 12% scrolls vertically. Two fingers choose between scroll and pinch by whichever travels 2 mm first. Contacts starting in the outer 4% of the width, reported as palm (`MT_TOOL_PALM`), or starting within 500 ms of a key press are ignored. Motion is 15 px per mm, then flat or adaptive gain (adaptive: 0.8 + 0.25 per px/ms, up to 2.5).

`zwp_pointer_gestures_v1` v3 sends pinch (two fingers: scale, rotation), hold (three or four fingers resting) and swipe (three or four fingers, after 3 mm; a hold ends cancelled) to the client under the pointer. Horizontal three- and four-finger swipes preview the neighboring workspace with a live offset. Left selects the next workspace and right selects the previous one. Release commits after 80 logical pixels, or after 24 logical pixels at 0.6 px/ms or faster in the same direction with motion in the last 50 ms. Short or cancelled gestures snap back. If another output already shows the destination, a committed swipe focuses that output. Vertical swipes go to the client.

`gestures { ... }` accepts `swipe-3-left`, `swipe-3-right`, `swipe-4-left` and `swipe-4-right`. Each takes `workspace`, `client`, `none` or a keybinding action such as `layout next`. The first movement selects the action. Keybinding actions use the same release thresholds as workspace swipes. For unset entries, `workspace-swipe = no` forwards horizontal swipes to clients; otherwise they switch workspaces.

Touchscreen: `output = <connector-name>` in a matching input block maps the device to that output. The primary output is used when the mapping is absent or the connector is unavailable. A touch down focuses the hit window without moving the pointer. Each contact delivers `wl_touch` events to its initial surface, batched by evdev report. Device loss and dropped reports cancel affected sequences.

`zwp_tablet_manager_v2` v1 announces tablets, pens, erasers, airbrushes, mouse and lens tools, and pads. Tools use the same output mapping as touchscreens. Hover tracks the hit surface, with a grab during tip or button holds. The protocol delivers proximity, position, pressure when supported, tip and tool buttons per report. Pads expose one mode and send buttons, ring angles and strip positions to the client under the active tool. Rings use evdev `ABS_WHEEL` or `ABS_THROTTLE`, with negative values ending contact. Strips use `ABS_RX` or `ABS_RY`, with zero ending contact. Pad proximity loss or focus loss ends active ring and strip sequences.

Keyboard: `keyboard-layouts = dk,us` enables Danish and US XKB layouts in that order. Use comma-separated layout names from the installed XKB rules. If unset, wm reads `XKB_DEFAULT_LAYOUT`. The NixOS module defaults that variable to `services.xserver.xkb.layout`. Without either setting, the seat uses its normal backend or virtual keyboard keymap. An optional `keyboard-keymap = <path>` supplies a compiled XKB v1 file, relative to the config file, with groups in the explicitly listed order. `Mod+Shift+Space` runs `keyboard-layout next`, wrapping to the first layout. The selected group goes to the focused client's `wl_keyboard.modifiers` and the input-method grab. Reload keeps the selection by name if present. `wm_panel_v1` v4 sends `keyboard_layout(index, name)` on bind and change. The index is zero-based and a null name means the seat uses its normal backend or virtual keyboard keymap. The v5 `keyboard_layout_switchable` event reports whether at least two layouts are configured. The rail shows the short name only in that case. Clicking sends `next_keyboard_layout`, which uses the same action as the shortcut. Trace: `keyboard-layout <index> <name>` or `keyboard-layout none`.

Flows drive fake devices: `WM_TEST_EVDEV=kind:name:fifo,...` (headless only; kinds `touchpad`, `touchscreen`, `mouse`, `keyboard`, `keyboard-mouse`, `tablet`, `tablet-pad`) reads `input_event` records from the FIFOs; no real device is opened.

## Input lock

For games and VMs. `zwp_keyboard_shortcuts_inhibit_manager_v1` v1: while the inhibiting surface has keyboard focus (`active` sent; `inactive` on focus loss), every key goes to it: no bindings, no `global-keys`/`exclusive-keys` routing. Second inhibitor on a surface: `already_inhibited`. `WM_TEST_NO_SHORTCUTS_INHIBIT` hides the global (tests). `zwp_pointer_constraints_v1` v1: a lock or confinement is active while the pointer is over its surface (`locked`/`confined`, `unlocked`/`unconfined`); oneshot ones end for good on deactivation. Locked: real motion leaves the pointer in place. Confined: clamped to the surface content. Regions and cursor hints are ignored. Second live constraint on a surface: `already_constrained`. `zwp_relative_pointer_manager_v1` v1: real motion sends accelerated and raw deltas to the relative pointers of the client under the pointer, including while locked. The deltas match when the input source supplies only one.

## Session lock

wm: `ext_session_lock_manager_v1` v1 (`handlers/session/session_lock.rs`). `lock` while no live lock client exists: the session is locked at once (`locked` sent), a second live client gets `finished`. While locked: every non-lock surface has no rectangle (not drawn, no hit test, no focus), keyboard focus is the lock surface (none without one), no binding, `global-keys`, portal shortcut, panel or portal action runs, keys are not forwarded to Xwayland, desktop animations end. Direct output captures show only the lock frame, while direct window captures and portal share streams are black. Pre-lock copies still in flight cannot publish after lock. Each output shows the background color until its lock surface maps. The lock client can request a lock surface for each newly added output. A second lock surface for the same output gets `duplicate_output`, and a role-bearing surface gets `role`. A lock client that crashes or breaks the protocol leaves the session locked; a new lock client takes over (relaunch). Only `unlock_and_destroy` from the owner unlocks; `destroy` while locked is `invalid_destroy`. Caps Lock toggles the locked Lock modifier for every client. Trace: `session-lock 1|0`, `lock-client 1|0` (live owner), `action`s are absent while locked.

Component `lock` (package `lock`, optional; absent binary: `Mod+L` shows the program-not-found notice):

Password text follows the compositor's XKB keymap and active group.

The locker derives the login name from the process UID through the system account database. Lock user and helper overrides require the headless harness marker.

- `lock`: takes the lock, shows blurred wallpaper (`LOCK_WALLPAPER`, else the `wallpaper { path }` image or first file of its directory; solid dark fill without), clock, date, avatar (`~/.face`, AccountsService icon, else initial) and name (GECOS), inset password field shared with the greeter: one dot per character, Caps Lock hint below, danger ring plus shake after a wrong password. Enter checks, Backspace/Escape edit. Exit 0 after unlock. Stdout lines for supervisors: `locked`, `drawn` (first frame sent and acknowledged), `denied`.
- Enter starts one `stilra-lock` PAM transaction through pamtester. The locker supplies the entered password on stdin. Press Enter with an empty field to start a fingerprint check when enabled by the PAM stack. Both authentication and account management must succeed before the locker releases the session. A missing helper or service leaves the session locked.
- The NixOS module installs the PAM service when lock is enabled. Standalone and Home Manager installations require the system administrator to configure `/etc/pam.d/stilra-lock`. Fingerprint enrollment and account restrictions belong to the system PAM stack.
- `lock --watch [--sleep on|off]`: wm starts this system-bus watcher as a companion. The user's logind `Session.Lock` signal starts `lock`. By default the watcher holds a logind `Inhibit("sleep", …, "delay")` file descriptor. On `PrepareForSleep(true)` it starts the lock and releases the descriptor after the client reports `drawn`. On `PrepareForSleep(false)` it reacquires the inhibitor. If the watcher cannot confirm the lock frame, logind's own delay timeout applies.

## Polkit agent

The optional package also installs `stilra-ssh-askpass`. Set OpenSSH's `SSH_ASKPASS` to its absolute path. It reads the prompt from the argument, masks passwords and key passphrases, and writes the submitted answer to standard output. Host key and permission confirmations offer Cancel and Confirm. Cancel or Escape exits unsuccessfully with no answer. The helper works independently of PolicyKit.

wm starts `stilra-polkit` when installed. The agent finds its logind session and registers with the system PolicyKit authority. Without an authority it exits quietly. Each challenge opens a centered, keyboard-exclusive layer dialog sized for its fields, details and footer. The buffer rounds up at fractional output scales. Concurrent challenges wait in arrival order. The administrator control selects among local users accepted by the authority, including primary and supplementary group members. Details reveals the action ID and supplied metadata, including a command when available. A single account appears as a caption. Multiple accounts open a picker. The dialog shows authentication progress and reports failed attempts inline. Hidden answers show dots and echo-on answers show text.

Only the distribution helper verifies credentials. Failed authentication starts a fresh helper, up to three attempts per challenge. Escape, Cancel, authority cancellation and session teardown discard the answer and stop the helper. Closing the last dialog releases the surface. The idle agent waits on descriptors. A clean session shutdown unregisters the agent. For VPN credentials, see [NetworkManager secret agent](#networkmanager-secret-agent).

Install the `polkit` or `desktop` package or set `programs.stilra.components.polkit = true;` in the NixOS or Home Manager module. Enable `security.polkit.enable = true;` on NixOS. Other distributions need polkit, logind and the distribution-provided setuid helper. On other compositors, start `stilra-polkit` with the graphical session and terminate it on logout. Run a single session authentication agent. A registration conflict emits one diagnostic.

Helper lookup checks `/run/wrappers/bin` before distribution libexec paths. The headless harness can set `STILRA_POLKIT_HELPER` when its system fixture marker is present. Helpers read the cookie on stdin. `STILRA_POLKIT_COOKIE_MODE=argv` supports older helpers and exposes the cookie in the process argument list.

## NetworkManager secret agent

The session starts the NetworkManager agent included with `stilra-polkit` when the companion is installed. It registers on the system bus with VPN hint support, accepts requests from the current NetworkManager owner, and registers again when that owner restarts. Login and an accessible user keyring must precede activation of profiles that depend on user secrets. The NixOS Stilra greeter enables GNOME Keyring by default when the authentication companion is enabled. The distribution's login PAM stack passes the login password to the keyring module and starts the daemon. A matching login keyring unlocks at password login, including after a reboot. Standalone and Home Manager deployments need a system administrator to configure a Secret Service provider and the display manager's PAM stack. Set `services.gnome.gnome-keyring.enable = false` when supplying another provider.

The agent looks up VPN and Wi-Fi passwords in the session Secret Service using the nm-applet attributes `connection-uuid`, `setting-name`, and `setting-key`. When the request allows interaction, missing or rejected credentials open a masked dialog. Wi-Fi uses a centered layer card. VPN uses a centered floating window that takes keyboard focus when it opens. The user can switch focus normally and drag the window by its heading. NetworkManager cancellation, Escape, and session exit dismiss the dialog. Agent-owned credentials are saved to the default Secret Service collection when available. The agent also handles NetworkManager save and delete requests. Profiles with credentials saved only in Plasma's wallet require entering them once in Stilra.

Each request shows its missing fields together. OpenVPN's auth dialog runs in external UI mode and supplies secret labels, visibility and challenge text. Password-based OpenVPN and 802.1x show the editable profile identity with a missing password. The agent reuses stored secrets when allowed, and prompts for fresh credentials when NetworkManager requires them. Remember password controls Secret Service writes for agent-owned fields. One-time responses and fields marked not-saved stay out of Secret Service. A passwordless login or a keyring with a different password can leave the collection locked. Interactive requests can use the provider's unlock prompt. When the collection is unavailable or its unlock is declined, the agent can ask for VPN credentials and use them for the current connection.

Changed identities update the matching profile through NetworkManager before the agent replies with the secrets. With Remember password selected, a changed VPN username updates a saved profile on disk. A changed VPN username without that selection and changes to unsaved profiles apply to the runtime profile. NetworkManager authorizes the profile write through PolicyKit. The dialog shows a busy state while saving and an inline error if authorization fails. If an activating connection has a snapshot with the previous identity, the agent returns the original reply and restarts that activation from the updated profile. It holds reusable secrets briefly for the replacement request. Identical pending requests share one dialog and its result. Cancel returns `UserCanceled` to NetworkManager. For VPN, the agent also deactivates the connecting profile and rejects repeat requests while deactivation is pending.

## Greeter

The NixOS greetd session sends compositor and greeter diagnostics to the journal under `stilra-greeter` and uses `/var/lib/stilra-greeter/cache` for its private writable cache.

`wm --greeter /absolute/path/to/stilra-greeter` runs the login screen on a private inherited Wayland connection. It uses fixed compositor settings and disables the public socket, Xwayland, application shortcuts, desktop companions, user configuration, and idle actions. wm exits with the greeter and stops it on compositor teardown. The live greeter uses the compositor's logind-managed KMS backend. On handoff it drops KMS and waits for logind to release session control before wm exits and greetd launches the selected session.

At live KMS startup, wm tries GPU cards before the simpledrm firmware framebuffer unless a card is explicitly selected. When no matching output is connected, wm waits for DRM device events or shutdown. The first-present deadline starts after a matching mode is selected.

The greeter restores the last available account and its session. It uses that account's readable wallpaper and falls back to a theme gradient. Left and Right cycle accounts. The session, user and power controls are available from the sign-in screen. Focus starts in the password field and returns there after an authentication error. Typing enables submission. Caps Lock, authentication messages and errors appear beneath the field.

## Desktop text fields

Desktop text fields show a focus border, dim placeholder, insertion caret and selection. The caret scrolls into view, blinks on a 1.1 s cycle with two-thirds on, restarts visible on input and stays visible after 10 s idle. Blur stops the deadline. Shift extends the selection. Ctrl+A selects all, and Ctrl+C/X/V copy, cut and paste plain text. Home and End move to the ends. Ctrl+arrows and Ctrl+Backspace/Delete operate by word. Drag selects a range, double-click selects a word and triple-click selects the field.

Masked credentials use dots with the same caret and selection. Masked text is unavailable to clipboard export.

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

`xdg_activation_v1`. A token is valid when, at `commit`, the client has keyboard focus and set the focused surface, or set a serial among the last 64 input serials while it has keyboard or pointer focus. Every token gets a unique unguessable name; the last 32 are kept. `activate` with a valid token issued at most 10 s earlier (`WM_TEST_TIME_SCALE` divides) focuses the toplevel, switching workspace like a panel activation. Unknown, invalid, used or stale tokens mark the toplevel urgent instead; focus stays. Tokens are single use. Urgency ends when the window gets focus or unmaps; the panel does not show it yet. Processes wm starts through `terminal`, `launcher`, `spawn` or a non-silent `start` get a valid token in `XDG_ACTIVATION_TOKEN`. Trace: `activation surface=<id> focus|urgent` per `activate` on a toplevel.

## Toplevel icons

`xdg_toplevel_icon_manager_v1` advertises sizes 32 and 64. `add_buffer` copies a square shm buffer (side 1–512, at most 8 per icon; else `invalid_buffer`) at once. `set_icon` stores the icon (theme name and images) for the toplevel, replacing any earlier one; null removes it. An icon used by `set_icon` is immutable (`immutable` error on change). Icons of gone toplevels are dropped. The panel receives mapped windows' icon metadata and pixels through `wm_panel_v1` version 8. Trace: `toplevel-icon surface=<id> name=<name|-> sizes=<list|->` per `set_icon`.

## Presentation feedback

Headless `--kms-fake clock` uses modeled KMS flip completion for both renderers. Vulkan composition must finish on its render fence before the modeled output can display that frame. Feedback, frame callbacks and release points follow the modeled flip.

`wp_presentation` v2 reports CLOCK_MONOTONIC time on the same readiness signal as frame callbacks. Headless software uses the frame tick and refresh period. Vulkan reports submitted feedback on render fence completion and paces completed callbacks on the refresh grid. Nested uses host frame completion with unknown refresh. KMS uses the DRM timestamp and vblank sequence, with zero refresh under VRR. Fixed refresh targets repaint 4 ms before the next predicted vblank, capped at half a refresh period, when work is queued. VRR submits available work without the fixed-refresh deadline or an idle repaint timer. Headless and nested set ZERO_COPY on feedback for the surface supplying the direct frame. Synchronized KMS presentation sets VSYNC, and page flips also set HW_CLOCK and HW_COMPLETION. Replaced unsubmitted commits, hidden surfaces, and destroyed surfaces discard outstanding commit feedback. Disconnect drops the surface and its feedback.

A fixed-refresh vblank queued for callbacks can overlap repaint for the same refresh. Presentation feedback, FIFO barriers and retired scanout buffers keep their own completion.

- `wp_fifo_v1`: `set_barrier` records a barrier on application. The existing frame completion clears it. `wait_barrier` delays a subsequent commit while the visible surface's barrier is active. Synchronized subsurfaces ignore waits.
- `wp_commit_timer_v1`: `set_timestamp` gives the next commit an earliest presentation time on the same clock. A one-shot timer makes that commit eligible and the backend presents it on its ordinary frame schedule. Both timing protocols are available to sandboxed clients.
- A parent commit applies synchronized descendants' cached commits and subsurface placement in the same frame. The group waits for every member's timestamp and buffer readiness, and for applicable FIFO barriers.
- Destroying a surface releases pending frame callback IDs without sending a frame event.

Exception: surfaces in a captured toplevel's tree that are hidden (covered, other workspace) get frame callbacks and presented feedback at stream rate, timed by the capture frame that contains the commit; they are never sent `suspended`.

## Small protocols

- Core globals: `wl_compositor` v6, `wl_subcompositor` v1, `wl_shm` v1, `wl_seat` v5, `wl_data_device_manager` v3, `xdg_wm_base` v3, `wl_output` v4 per output, `zxdg_output_manager_v1` v3 and `zwlr_layer_shell_v1` v4.
- `wl_surface.set_input_region`: applies on commit in surface-local coordinates. An empty region passes input through, including on panel toasts. A null region restores the default hit area.
- `zwlr_virtual_pointer_manager_v1` is headless only. `xwayland_shell_v1` is visible only to the XWayland peer. `wp_fractional_scale_manager_v1` is suppressed by `WM_TEST_NO_FRACTIONAL_SCALE`. `wp_linux_drm_syncobj_manager_v1` requires a timeline-capable DRM device.

- `wp_drm_lease_device_v1`: restricted to ordinary clients in headless `--planes default --kms-fake default` sessions. Advertises the fake non-desktop connector `FAKE-VR-1`. Grant withdraws it, a competing request finishes without a lease, and destroying the lease or disconnecting restores the connector. Device and lease descriptors are fake eventfds. No hardware DRM path.
- `wl_data_device.start_drag`: the origin's button, key or touch-down serial starts a drag. A pointer or key drag follows the pointer. A touch drag follows its initiating contact. Releasing the initiating input drops the drag, and Escape cancels it. An optional drag icon follows the drag above all surfaces using its committed surface offset. It is excluded from hit testing and hidden when the drag ends.
- `xdg_popup.grab` accepts a button, key or touch-down serial delivered to its client. Touch outside the popup dismisses it. A child popup mapped without its own grab (a hover-opened submenu) stays inside the parent's grab: pressing it does not dismiss the chain, and Escape dismisses that child first.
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
- `zwlr_output_power_manager_v1`: only clients outside a Wayland security context can bind this session-wide control. Changing a power object's mode affects its output and sends that output's current mode to its other power objects. New objects get the current mode. Idle screen-off blanks every output. Input wakes powered-off outputs.
- D-Bus `org.freedesktop.ScreenSaver` exposes `Inhibit` and `UnInhibit` on the session bus. Cookies belong to the calling peer and expire on disconnect. The portal Inhibit interface forwards the idle flag through `wm_share_v1` v3. Closing the request or disconnecting releases the inhibitor.
- Trace: `idle dim|lock|screen-off|suspend|resume`, `idle notify <ms> idled|resumed`, `output-power on|off`, `idle-spawn <pid>`.

## Diagnostics

Components with the Stilra session marker write to stderr and to their own
append-only logs under `$XDG_STATE_HOME/stilra/logs` (default
`~/.local/state/stilra/logs`). Standalone components outside Stilra use stderr
only. The session launcher, running compositor and greeter initialize their
own persistent logs.
`STILRA_LOG_DIR` overrides the directory. The NixOS greeter service sets it to
`/var/lib/stilra-greeter/logs`. A component retains its current log and two
rotations of up to 2 MiB each.

Applications started by wm, the panel dock or the file manager have stdout and
stderr combined in `apps/<app-id>.log` under the same directory. At launch, a
log over 2 MiB rotates, keeping two older logs. An app writes to the file it
opened at launch, which can grow past 2 MiB and remains writable after the
launcher exits. The ID comes from the desktop entry or autostart rule when
available, and from the executable name for other commands. The launcher's
log records the command, child PID and exit status or signal at reap time.

One-shot `wm` commands, including `--check-config`, `--default-config` and
`--dry-run`, send diagnostics to stderr only and create no crash reports.

Records carry Unix wall time in seconds, monotonic nanoseconds, PID, level,
component and category. `STILRA_LOG` accepts a level or comma-separated level
overrides, for example `warn,wm=info,input=debug`. Category overrides take
precedence over component overrides. The default level is info.
Panics and fatal errors write a crash report with build information, backtrace
and up to 64 recent records, then print its path to stderr. A saturated
logging queue counts dropped records and reports the count once it drains.
Crash reports use records from the crashing process. The `stilra-logs` reader
and support bundle use local diagnostic files only.

The compositor records renderer selection and device fallback, output geometry
and scale, client lifecycle and protocol errors, buffer failures and config
reload results. Client app IDs arrive after connection and share the same client
identifier as the connection record. Toplevel and layer roles record their
first commit and map. A toplevel still waiting five seconds after its first
commit emits one warning. On KMS and nested outputs, slow compose calls are grouped into ten-second
windows against the fastest active output's refresh budget. The summary gives
approximate p50/p99 over slow calls. The next frame that paints a surface
samples surface paint time and reports the most expensive paint call in that
sample. For a successfully submitted worst Vulkan frame, the warning breaks
CPU time into upload and setup, blur, draw recording, queue submit and fence
export and publication. The wait field measures the nonblocking readiness
check for the previous frame's fence when there is one. GPU execution and
display presentation complete outside this measurement.
The greeter records its remembered and chosen sessions and greetd handoff.
The Stilra session launcher logs successful exits and SIGHUP, SIGTERM and
SIGINT termination at info level. Other unsuccessful exits are warnings.
Wayland clients report compositor socket closure at info level. KMS reports
removed or revoked input devices at info level.

`stilra-logs` shows recent records. From a checkout, `just logs` runs the same
tool. `--follow` follows rotation of current files,
`--component` matches a component or category, `--level` matches one severity,
and `--since` takes a date understood by GNU date. `--bundle FILE.tar.gz`
includes current and rotated component and app logs, crash files, and system
information.
`--problems` scans current and rotated component logs in the selected directory.
It prints the latest Wayland session, build commit, renderer and outputs,
then groups warnings and errors since that compositor started by category
with newest records first. If the startup record is missing, it uses the
retained history.

On the running desktop, `stilra-profile record 30s` captures in-process spans
and Linux resource samples. `start`, `status`, and `stop` control an open-ended
recording, and `report DIR` re-analyzes a saved recording offline. `scenario`
captures guided phases and writes their report in one command. `diff` compares
paired captures, and `gate` distinguishes regressions from invalid evidence.
Deep call-stack sampling requires `--perf`. See
[profiling](profiling.md) for capture and interpretation.

## Trace contract

See [trace format and events](trace.md).

Session profiling accepts `start`, `stop`, `status` and `dump [absolute-directory]` over
the Wayland session's `.profile` Unix datagram socket. `STILRA_PROFILE=1`
starts recording at compositor startup. `status` acknowledges socket readiness.
A dump copies the recording and writes
`wm.trace.json`, `frames.jsonl` and `session.json`. The compositor forwards
recording commands to local GUI components with a registered profile socket.
