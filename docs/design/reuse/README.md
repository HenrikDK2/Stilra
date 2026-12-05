# Shared code extraction plan

Goal: apps write less code for the same behavior; shared APIs friendly (AGENTS.md "Reuse"). Each slice reports app code lines before -> after. Delete this doc when all slices merge.

## Crates

- `stilra-os` (`libs/os`): xdg dirs (empty-var filter, HOME fallback), `fs::write_atomic` (unique temp + fsync + rename + mode), random bytes/hex. std only.
- `stilra-config`: lexer + diagnostics lifted from wm-core parser (Line, Word, uncomment, block_header, Diagnostic); wm-core uses it. Values: color, bool, int, duration, enum. Layout-preserving edit API (calibrate). Depends on `stilra-os`.
- `stilra-wlclient`: C1 globals, output tracker, shm SlotRing, readiness source (flush/prepare_read/WouldBlock), deadline timerfd. C2 layer surface, xdg toplevel/popup, frame clock. C3 seat input on `stilra-keymap` (repeat via deadline), cursor shape. Depends on `stilra-sys` (first shared -> wm edge; allowed, unsafe stays in stilra-sys).
- `stilra-ui`: pure layer (Rect merged with raster's, saturating inset; rect-list damage; theme; Painter + shadow; Label cache; Icon facade over `stilra-icons` + raster glyphs; interact/focus; widgets; scroll/layout; text edit) + window layer (window, popup, menu, tooltip, dialog, toast) over `stilra-wlclient`. App owns the loop: toolkit gives fd + prepare/dispatch. Static widget structs, no per-frame dyn or allocation.
- `stilra-desktop`: ini + desktop entry moved out of `stilra-icons`, then Exec codes, NoDisplay, localized names, mime.
- `stilra-share-protocol`: generated `wm_share_v1` bindings, client/server features (replaces 3 generation sites).
- `stilra-test` (dev-dep): sandbox dir + XDG env, KillOnDrop, watchdog, fd wait. `stilra-dbus` feature `test-support` (TestBus, ScriptedPeer).
- `stilra-time`: TZif, tz rules, calendar from panel-system. Move when files starts.

Not shared: capture scale kernel (integer, hot path) vs stilra-image (f64); panel damage index map; wallpaper transition columns; svg CSS colors stay in stilra-svg.

## Slices

| Slice | Scope | Waits for |
| --- | --- | --- |
| S-A | stilra-os; switch calibrate, wallpaper playlist, stilra-font discovery, panel-media audio, wm-x11 tests | none (compositor main/xwayland after share-cursor; icons dirs after panel-icons; portal after S10/S11) |
| S-G | stilra-test + dbus test-support; switch dbus, panel media/system, wm-x11, font tests | none (portal tests after S10/S11) |
| S-H | Python flow helpers: frame_pixels.py, flow session spawn, bench_stats.py | none (share flows after capture + S10/S11) |
| S-B | stilra-config: lexer lift (config flow proves no change), values, calibrate edit | S-A, share-cursor, panel-icons |
| S-C | stilra-wlclient C1+C2; consumers wallpaper, calibrate | clean-sys |
| S-L | stilra-desktop from stilra-icons | panel-icons |
| S-D | stilra-ui foundation; consumer panel | panel-finish, panel-blur, panel-icons |
| S-E | wlclient C3; panel input + keyboard to stilra-keymap | S-C, S-D |
| S-F1 | widgets + interact + focus; consumer panel | S-D, S-E |
| S-F2 | popup/menu/tooltip extracted from panel popup*.rs | S-F1 |
| S-F3/F4 | scroll/layout/thumb, edit/dialog/toast; consumer picker | S-F2, S11 |
| S-I | compositor test harness + shm file; bench buffers.rs before/after | share-cursor, panel-blur, S7 |
| S-J | stilra-share-protocol | S10, S11, share-cursor, S7 |
| S-M | stilra-time | files start |
| S-N | `stilra_desktop::Launch` + `Children` (env cleanup, optional setsid and activation token, reaping); wm spawn, companion, portal use it | none |
| S-O | `stilra_dbus::own_name` + `NameWatch`; wm-portal frontend and name, panel-media notifications name and MPRIS players use them | none |
| S-P | `stilra_color::Rgba` (hex parse/format, premultiply, lerp); replaces svg `Rgba`, config `Color` storage, raster `Color` premultiply (`From<Rgba>`), picker theme hex parse. wm-calibrate `Color`, wm-wallpaper `parse_color`, wm-bench content are not color types: unchanged | none |

Perf: no allocation in configure/frame/input dispatch; no wakeup or syscall beyond the app's existing poll; panel bench row before/after on each panel switch slice.
