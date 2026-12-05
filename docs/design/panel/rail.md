# Rail interaction design

Reference render (apps: one bookmark running with two windows, workspaces 1 active, 2 empty slot): [rail.png](rail.png).

Scope: rail column, workspace switcher, app section, their popups. Dashboard, clock, calendar: `dashboard.md`. Status group popovers: `README.md`. Status column: `now` = implemented, `next` = specified, not built yet.

## Rail

| Item | Value |
|---|---|
| Position | left edge, 8 px margin top/left/bottom, 72 px wide, 20 px corners |
| Exclusive zone | 72 + 8 margin = 80 px |
| Order top to bottom | workspace switcher, separator, app section, flexible gap, LIVE chip (only while capture runs), status group, clock |
| Overflow (short output) | app tiles that would reach LIVE/status group hide from the end; switcher never hides |
| Click on glass between controls | nothing |
| Keyboard | Tab/arrows move focus ring across visible controls top to bottom; Enter/Space activates; Esc drops focus |
| Nested mode | same rail inside the nested output; clicks arrive through host pointer, capture mode included; popups are `xdg_popup`s of the nested output |

## Workspace switcher

Single column of 40x24 px pills (x 16, pitch 30), top at y 12. Shown: every occupied workspace, the active one, and one empty slot (lowest number not occupied and not active) when fewer than 10 are shown. Order by number. Label = workspace number (10 shows `0`).

| State | Look | Source |
|---|---|---|
| active | accent fill, ink number | `ext_workspace` active flag |
| occupied | occupied fill, text-1 number, 4 px dot top-right | not hidden |
| empty slot | 1 px outline, text-3 number | hidden flag |
| urgent | occupied fill, danger number and dot; `wm_panel_v1` `urgent` event of a window on it that has no focus (xdg-activation without valid token, X11 urgency hint); ends when that window gets focus | now |

| Input | Result | Status |
|---|---|---|
| Left click pill | switch to that workspace (`ext_workspace` activate + commit) | now |
| Left click active pill | nothing | now |
| Middle / right click | nothing | now |
| Scroll over switcher | previous/next visible workspace; no wrap | now |
| Drag | none | - |
| Hover pill | 8% overlay + preview popup (layout sketch, mode, shortcut) | now |
| Keyboard focus + Enter/Space | same as click | now |
| Super+1..0 | switch (wm, unchanged) | now |
| Switch by any means | pills re-lay out; hover is cleared until the pointer moves | now |

Empty state, one workspace: active pill plus one empty slot (2 pills). All 10 occupied: 10 pills, no slot.

## App section

Tiles 44x44 px (x 14, pitch 52) below the separator. Content: bookmarks that are installed (resolved through `.desktop` files), then running apps that are not bookmarked, in window-open order. Running app without a `.desktop` file shows a letter-less generic glyph and no launch. Bookmarks: `dock = <desktop ids>` in the `panel` config block. Unset: first installed of terminal (foot, kitty, alacritty, wezterm), browser (firefox, chromium, google-chrome, brave-browser), file manager (files, org.gnome.Nautilus, thunar, org.kde.dolphin, pcmanfm, nemo). Unknown or uninstalled ids in the key are skipped. Installing or removing a `.desktop` file in an applications directory updates the tiles at once (directory watch; a directory missing at start is not watched).

| State | Look |
|---|---|
| bookmarked, not running | icon only |
| running | icon + 6 px bar on the rail edge |
| focused | soft fill, accent icon, 20 px bar |
| several windows | extra 4 px mark above the bar |
| urgent | danger icon and mark while any window of the app is urgent (same source as the switcher) |

| Input | Result | Status |
|---|---|---|
| Left click, not running | launch the `.desktop` entry (`Exec`, detached) | now |
| Left click, running, not focused | activate its first window (switches workspace) | now |
| Left click, focused, several windows | activate the next window of the app, wrapping | now |
| Left click, focused, one window | nothing (no minimize in wm) | now |
| Middle click | launch another instance (new window); no entry: nothing | now |
| Right click | context menu (below) | now |
| Hover | 8% overlay; tooltip with app name after 500 ms (below) | now |
| Scroll over tile | cycle the app's windows (next/prev) | now |
| Keyboard focus + Enter/Space | same as left click | now |

Empty state, nothing installed and nothing running: no tiles, no separator; switcher and status group stay.

## Popups

All rail popups are `xdg_popup` children of the rail layer surface: 10 px right of the rail, vertically centered on the control, 12 px notch aimed at it, constraint adjustment flip/slide so they stay on the output. Only one rail popup at a time; opening another replaces it.

| Popup | Opens | Contents | Click inside | Closes |
|---|---|---|---|---|
| Workspace preview | hover pill | sketch, mode, shortcut | nothing, stays open | pointer leaves pill and popup; Esc |
| App tooltip | hover tile 500 ms | app name, window count | nothing, stays open | pointer leaves tile and tooltip; any click; Esc |
| App menu | right click tile, or Menu/Shift+F10 on focus | rows below | on empty area (padding): nothing, stays open; on a row: runs it, closes | click outside (the click is consumed, not passed on); Esc; Tab out; app tile removed |

App menu rows (disabled ones are dimmed and ignore clicks):

| Row | Shown when | Action |
|---|---|---|
| New window | entry exists | launch |
| Window titles (up to 8) | running | activate that window |
| Pin to rail / Unpin | entry exists | rewrite the `dock` line in the config file; the panel reloads from it |
| Close window | focused window of the app | foreign-toplevel close |
| Quit all | running | close every window of the app |

Menu keys: Up/Down move, Enter runs, Esc closes. First row focused on open.

Nested mode: popups use the nested output size for flip/slide; clicking outside closes through the same grab as on a real output.
