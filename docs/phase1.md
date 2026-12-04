# Phase 1 spec

Minimal tiling Wayland compositor. Deferred: panels, widgets, themes, animations, XWayland, GPU composition, KMS backend.

## Behavior

- Tiling per workspace using the workspace's current layout (see Config). No floating.
- New window: focused, takes slot 1. Close: focus the next.
- Border 2 px: distinct color when focused, dim otherwise.
- Focus: prefer perpendicular overlap and nearest facing edge in the arrow's direction; otherwise nearest center. No wraparound.
- Move: swap with that neighbor, focus follows the window.
- Fullscreen: per-window toggle, covers output, no border, sets xdg_toplevel `fullscreen`. Directional focus and swap do nothing while fullscreen.
- Ten workspaces, one visible. Keys 1-9 -> 1-9, key 0 -> 10. Send does not follow.
- Launcher is external and needs `zwlr_layer_shell_v1` (keyboard-interactive overlay), which wm implements.

## Config

A layout is a row of columns with relative widths; windows stack vertically, equally split, inside a column. Layouts are data, never code.

Read `--config <file>`, else `$XDG_CONFIG_HOME/wm/config`, else use built-in defaults. One directive per line. `#` starts a comment. Invalid directives report file, line and reason before socket creation.

```
bind <combo> <action> [args]
unbind <combo>
terminal <command...>
launcher <command...>
pass <combo> to <app-id-pattern> [exclusive]
```

- Bindings start with the defaults below. The last bind or unbind for a combo wins. Actions are `terminal`, `launcher`, `focus|move left|right|up|down`, `fullscreen`, `layout next|prev`, `workspace|send 1..10`, `close`, and `exit`.
- Combos use case-insensitive US key names or `code<N>` (evdev 0..767), optionally prefixed by `Mod+`, `Super+`, `Alt+`, `Ctrl+`, or `Shift+`.
- Command arguments split on whitespace. CLI overrides environment, then config, then built-in commands.
- Pass rules match mapped toplevel app IDs on every workspace. Matching is case-sensitive, with optional `*` at either end. Each matching client's keyboards receive the press and release once.
- A binding wins unless any rule for the combo is exclusive. Exclusive routing suppresses ordinary focused delivery even with no target. Other pass rules preserve focused delivery. Releases follow the press recipients through modifier and focus changes. Unmap releases held keys.
- Deliberate protocol stretch: unfocused keyboards receive modifiers and key without enter or leave. Without a pass rule, only the focused client receives keys.

Custom layouts replace the built-ins. With no layout directives, both built-ins apply.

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

`Mod` = Super; `--mod alt` makes it Alt. The table lists defaults. Matching uses evdev keycodes and tracked modifiers.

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
- `--backend kms`: single text-VT output, atomic flips and physical seat; [options and acceptance](hardware-test.md).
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
| `pass` | window id | key forwarded to an unfocused keyboard |
| `action` | action name | dispatch finished (spawn: `exec` requested) |
| `spawn` | child pid | child created |
| `map` | window id | first buffer commit of a new toplevel |
| `focus` | surface id, or 0 for no focus | keyboard focus changed |
| `frame` | frame seq | composed frame handed to backend |
| `present` | frame seq | host presentation/frame done or KMS flip completion |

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
