# Rail interaction design

Reference render (apps: one bookmark running with two windows, workspaces 1 active, 2 empty slot): [rail.png](rail.png).

See [panel](README.md) for geometry and [dashboard](dashboard.md) for status controls.

## Rail

| Item | Value |
| --- | --- |
| Click on glass between controls | nothing |
| Keyboard | Tab/arrows move focus ring across visible controls top to bottom; Enter/Space activates; Esc drops focus |

## Workspace switcher

Single column of 40x24 px pills (x 16, pitch 30), top at y 12. Shown: every occupied workspace, the active one, and one empty slot (lowest number not occupied and not active) when fewer than 10 are shown. Order by number. Label = workspace number (10 shows `0`).

| State | Look | Source |
| --- | --- | --- |
| active | accent fill, ink number | `ext_workspace` active flag |
| occupied | occupied fill, text-1 number, 4 px dot top-right | not hidden |
| empty slot | 1 px outline, text-3 number | hidden flag |
| urgent | occupied fill, danger number and dot; `wm_panel_v1` `urgent` event of a window on it that has no focus (xdg-activation without valid token, X11 urgency hint); ends when that window gets focus |

| Input | Result |
| --- | --- |
| Left click pill | switch workspace (`ext_workspace` activate + commit; wm traces `action workspace`) |
| Left click active pill | nothing |
| Middle / right click | nothing |
| Scroll over switcher | previous/next visible workspace; no wrap |
| Drag | none |
| Hover pill | 8% overlay + preview popup (layout sketch, mode, shortcut) |
| Keyboard focus + Enter/Space | same as click |
| Super+1..0 | switch (wm) |
| Switch by any means | pills re-lay out; hover is cleared until the pointer moves |

Empty state, one workspace: active pill plus one empty slot (2 pills). All 10 occupied: 10 pills, no slot.

## App section

Tiles 44x44 px (x 14, pitch 52) below the separator. Content: bookmarks that are installed (resolved through `.desktop` files), then running apps that are not bookmarked, in window-open order. Running app without a `.desktop` file has no launch action; missing icons fall back as described in [panel behavior](README.md#panel-behavior). Bookmarks: `dock = <desktop ids>` in the `panel` config block. Unset: first installed of terminal (Alacritty, alacritty, foot, kitty, org.wezfurlong.wezterm, wezterm), browser (firefox, chromium, google-chrome, brave-browser), file manager (files, org.gnome.Nautilus, thunar, org.kde.dolphin, pcmanfm, nemo). Unknown or uninstalled ids in the key are skipped. Installing or removing a `.desktop` file in an applications directory updates the tiles at once (directory watch; a directory missing at start is not watched).

| State | Look |
| --- | --- |
| bookmarked, not running | icon only |
| running | icon + 6 px bar on the rail edge |
| focused | soft fill, accent icon, 20 px bar |
| several windows | extra 4 px mark above the bar |
| urgent | danger icon and mark while any window of the app is urgent (same source as the switcher) |

| Input | Result |
| --- | --- |
| Left click, not running | launch the `.desktop` entry (`stilra-desktop`, detached) |
| Left click, running, not focused | activate its first window (`zwlr_foreign_toplevel`; switches workspace) |
| Left click, focused, several windows | activate the next window of the app, wrapping |
| Left click, focused, one window | nothing (no minimize in wm) |
| Middle click | launch another instance (new window); no entry: nothing |
| Right click | context menu (below) |
| Hover | 8% overlay; tooltip with app name after 500 ms (below) |
| Scroll over tile | cycle the app's windows (next/prev) |
| Keyboard focus + Enter/Space | same as left click |

Empty state, nothing installed and nothing running: no tiles, no separator; switcher and status group stay.

## Popups

All rail popups are `xdg_popup` children of the rail layer surface: 10 px right of the rail, vertically centered on the control, 12 px notch aimed at it, constraint adjustment flip/slide so they stay on the output. Only one rail popup at a time; opening another replaces it.

| Popup | Opens | Contents | Click inside | Closes |
| --- | --- | --- | --- | --- |
| Workspace preview | hover pill | sketch, mode, shortcut | nothing, stays open | pointer leaves pill and popup; Esc |
| App tooltip | hover tile 500 ms | app name, window count | nothing, stays open | pointer leaves tile and tooltip; any click; Esc |
| App menu | right click tile, or Menu/Shift+F10 on focus | rows below | on empty area (padding): nothing, stays open; on a row: runs it, closes | click outside (the click is consumed, not passed on); Esc; Tab out; app tile removed |

App menu rows (disabled ones are dimmed and ignore clicks):

| Row | Shown when | Action |
| --- | --- | --- |
| New window | entry exists | launch |
| Window titles (up to 8) | running | activate that window |
| Pin to rail / Unpin | entry exists | rewrite the `dock` line in the config file; the panel reloads from it |
| Close window | focused window of the app | foreign-toplevel close |
| Quit all | running | close every window of the app |

Menu keys: Up/Down move, Enter runs, Esc closes. First row focused on open.

Nested mode: popups use the nested output size for flip/slide; clicking outside closes through the same grab as on a real output.
