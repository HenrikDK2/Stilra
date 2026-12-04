# Phase 1 spec

Minimal tiling Wayland compositor. Deferred: panels, widgets, themes, animations, XWayland, GPU composition, KMS backend.

## Behavior

- Tiling per workspace using the workspace's current layout (see Layouts). No floating.
- New window: focused, takes slot 1. Close: focus the next.
- Border 2 px: distinct color when focused, dim otherwise.
- Focus: prefer perpendicular overlap and nearest facing edge in the arrow's direction; otherwise nearest center. No wraparound.
- Move: swap with that neighbor, focus follows the window.
- Fullscreen: per-window toggle, covers output, no border, sets xdg_toplevel `fullscreen`. Directional focus and swap do nothing while fullscreen.
- Ten workspaces, one visible. Keys 1-9 -> 1-9, key 0 -> 10. Send does not follow.
- Launcher is external and needs `zwlr_layer_shell_v1` (keyboard-interactive overlay), which wm implements.

## Layouts

A layout is a row of columns with relative widths; windows stack vertically, equally split, inside a column. Layouts are data, never code.

File: `--layouts <file>`, else `$XDG_CONFIG_HOME/wm/layouts`, else the built-ins below. One layout per line; `#` starts a comment. Parsed at startup in `wm/core`; an invalid line exits non-zero with file and line number.

```
layout <name> <width>... [order=<col>,...] [overflow=<col>] [empty=collapse|keep]
layout master-stack 50 50
layout centered 25 50 25 order=2,1,3 overflow=3 empty=keep
```

- `<width>...`: one weight per column, left to right; normalized to the output width, so `25 50 25` and `1 2 1` are equal.
- `order`: column that receives window 1, 2, ...; default left to right. Columns may repeat (takes several windows before the next) or be omitted (never filled: a spacer unless it is `overflow`).
- `overflow`: column that stacks all further windows; default the last in `order`.
- `empty`: `collapse` (default) gives empty columns' width to the others proportionally; `keep` leaves them blank.
- Columns are 1-based. Any number of columns and layouts.

Each workspace remembers its layout; the first layout in the file is the default.

## Keybindings

`Mod` = Super; `--mod alt` makes it Alt. Alt+F4 is fixed. Matching uses evdev keycodes and tracked modifiers.

| Keys | Action |
| --- | --- |
| Mod+Return | terminal (`foot`; `--terminal`, `WM_TERMINAL`) |
| Mod+Space | launcher (`lookapp`; `--launcher`, `WM_LAUNCHER`, e.g. `wofi --show drun`) |
| Mod+Arrow | focus in direction |
| Mod+Shift+Arrow | move window in direction |
| Mod+F | toggle fullscreen |
| Mod+Tab, Mod+Shift+Tab | next, previous layout on the current workspace |
| Mod+1..9, Mod+0 | switch to workspace 1..9, 10 |
| Mod+Shift+1..9, Mod+Shift+0 | send window to workspace 1..9, 10 |
| Mod+D, Alt+F4 | close focused window |
| Mod+Shift+E | exit wm |

X11-only launchers (dmenu) need XWayland: deferred.

## Backends

- `--backend headless [--size WxH]`: renders to memory; input via `zwp_virtual_keyboard_v1`. Used by agents, tests, benchmarks.
- `--backend nested`: window on a host compositor via `wayland-client` + `wl_shm`; input from the host seat.

## Performance rules

- One thread, one epoll loop. Zero idle wakeups. Compose damage immediately. Pace visible frame callbacks with a one-shot headless timer (`--refresh Hz`, default 120), or a host frame callback when nested.
- Compose only on damage, only the damaged region.
- Key and commit paths: no blocking I/O, allocation or logging after startup. Generated Wayland events may allocate owned protocol arrays. Resizing a committed image may allocate its shadow. Spawn may block only for `fork`/`exec`.
- Tracing: preallocated buffer, one branch when disabled.

## Trace contract

`wm --trace <file>` buffers events and writes them on exit: `<CLOCK_MONOTONIC ns> <event> <arg>` per line.

| Event | Arg | When |
| --- | --- | --- |
| `key_in` | `<evdev keycode>:<0\|1>` | key read from backend |
| `action` | action name | dispatch finished (spawn: `exec` requested) |
| `spawn` | child pid | child created |
| `map` | window id | first buffer commit of a new toplevel |
| `focus` | surface id, or 0 for no focus | keyboard focus changed |
| `frame` | frame seq | composed frame handed to backend |
| `present` | frame seq | nested only: host presentation or frame done |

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
