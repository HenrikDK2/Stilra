# Panel dashboard, calendar, status group: interaction design

Scope: rail status group, rail clock, calendar popup, dashboard drawer, detail views. Rail workspaces, dock and mode chip: `rail.md`. Visual tokens: `README.md`. Status column: `now` = built by this slice, `later` = needs a backend or protocol not present, specified so the hook is stable.

Terms. Rail: 72 px strip. Dashboard: the drawer (332 px glass, 8 px right of the rail, bottom-anchored, height fits content). Popup: `xdg_popup` child of the layer surface, 10 px right of its anchor, 12 px notch aimed at the anchor. Anchor: the rail control or dashboard tile that opened it. Surface stack, innermost first: detail, calendar, dashboard.

## Global rules

| Situation | Result |
|---|---|
| Click empty area inside a popup or the dashboard glass | Nothing. Stays open. |
| Click on the rail while a popup or the dashboard is open | Acts on the rail control as usual. Opening another popup replaces the current one. |
| Click outside the panel (other client) | Dashboard and popups stay open until Esc or toggle. The layer surface is not grabbed: outside clicks reach the other client. |
| Esc | Closes the innermost surface: detail, then calendar or dashboard. Never skips a level. |
| Same trigger again (click the same rail control or Super key) | Closes the surface it opened. |
| Pointer leaves a popup | Stays open (no leave timer). Workspace previews are the only hover popups (rail.md). |
| Opening the calendar while the dashboard is open | Dashboard closes first; one big surface at a time. The calendar replaces it. |
| Opening the dashboard while the calendar is open | Calendar closes. |
| Hidden hardware or service | Control and tile absent, no placeholder, rest repacks. Open detail of a vanished device closes. Live, no restart. |
| Nested mode (wm inside a window) | Same behavior. Layout uses the nested output size. Detail renders inline in the dashboard when the output is narrower than 734 px (existing rule). Calendar popup constrained to the output: slides on Y, flips to the dashboard-width column when no room on the right. |
| Keyboard focus | Surfaces take keyboard on demand when opened by key or click. Focus ring (2 px accent, 2 px gap) shows only for keyboard-driven focus. |

## Rail status group

One icon per present service, vertical, 28 px hit height. Order: Wi-Fi, Ethernet, VPN, Bluetooth, volume, brightness, notifications, battery, chevron.

| Element | Hover | Left click | Right click | Scroll | Status |
|---|---|---|---|---|---|
| Wi-Fi icon | Hover tint; tooltip later | Detail popup: network list | Toggle Wi-Fi on/off | none | now (click), later (right click) |
| Ethernet icon | tint | Detail popup: link info | none | none | now |
| VPN icon | tint | Detail popup: VPN list | Toggle the first VPN profile | none | now (click), later (right) |
| Bluetooth icon | tint | Detail popup: device list | Toggle adapter power | none | now (click), later (right) |
| Volume icon | tint | Detail popup: output list | Mute toggle | Up/down: volume ±5 % per notch, clamp 0..100 | now (click), later (right, scroll) |
| Brightness icon | tint | Detail popup: level | none | Up/down: ±5 % | now (click), later (scroll) |
| Notifications icon | tint | Detail popup: notification list | Toggle Do not disturb | none | now (click), later (right) |
| Battery icon | tint | Detail popup: percent, state, time left | none | none | now |
| Chevron | tint | Opens or closes the dashboard | none | none | now |
| Rail clock | tint | Opens or closes the calendar popup | none | none | now |

### Status group look

| Part | Spec |
|---|---|
| Container | One neutral card (card token, 14 px corners), full rail inner width (56 px), 6 px padding. Not accent filled: accent only marks state. |
| Icons | One size: 18 px glyph centered in a 28 x 28 hit cell, 2 px gap between cells. Same stroke weight everywhere. |
| Icon colors | Active or connected: accent text. Off, disconnected: text-3. Never accent fill on the card. |
| Volume | Speaker icon only, no percent text. Level shows as a 2 px arc ring around the icon (accent over track), so the narrow rail never truncates text. Muted: slash icon, no ring. |
| Media | Play or pause icon only, no title text. Playback position: same ring style when the player reports length; no ring otherwise. Hover popup text is the click detail (full title, paged). |
| Brightness | Sun icon with the same ring. |
| Battery | Battery glyph with fill level; percent only in its detail. Low (< 15 %, not charging): danger color. |
| Notifications | Bell; unread: 6 px accent dot top-right of the cell. |
| Divider | 1 px separator line, 24 px wide, between network group (Wi-Fi, Ethernet, VPN, Bluetooth) and level group (volume, brightness, media, battery, notifications). |
| Chevron cell | Last cell, full card width, 24 px high, separator line above, text-3 chevron pointing up while closed and down while open. This is the affordance: the whole card bottom row reads as "expand". Hover tint, origin tint while the dashboard is open. |
| Clock | Below the card, 8 px gap, stacked HH / MM mono 20 px semibold, text-1, no card. Open calendar: accent soft tint behind it. |
| Absent hardware | Cell and its divider removed; cells repack with no gaps. A group with no cells drops its divider. |

Tooltips: no tooltip popups in this slice (they would add xdg_popup churn on every hover; the icon plus the click detail covers it). Revisit after the optimization phase.

Icon state: accent text when active or connected, text-3 when off or disconnected. The control that owns an open popup or the dashboard keeps the accent soft tint (origin tint).

## Rail clock

| Element | Input | Result |
|---|---|---|
| Stacked HH / MM mono text | Left click | Toggle calendar popup (anchor: the clock) |
| | Super+N | Same as click |
| | Hover | Hover tint |
| | Minute tick | Repaint text; open calendar repaints its big time |

## Calendar popup

Anchor: rail clock. Position: 10 px right of the rail, bottom aligned to the clock, slides up when it would leave the output. Size: 316 px wide, height fits content (about 372 px), 18 px corners, popover glass, notch at the clock. Opening always shows the current month.

| Element | Content | Click | Scroll | Keys |
|---|---|---|---|---|
| Time | 46 px light, accent colon, 12 h or 24 h per config | none | none | none |
| Date line | Long date, text-2 | none | none | none |
| Today button | Pill right of the month title, shown only when the shown month is not the current month | Return to current month | none | `T` or Home |
| Month title | `December 2026` | none | none | none |
| Prev, next buttons | Chevrons right of the title, 28 px | Show previous or next month | Scroll up/down over the grid: prev/next month | Left or Page Up: prev month; Right or Page Down: next month |
| Weekday header | Mo..Su, text-3 | none | | |
| Week numbers | Left column when config `iso` is set, text-3 | none | | |
| Day cell | 6 rows x 7 columns, other-month days text-3 | Select (accent ring) that day. No other action; no event backend. Click on an other-month day also switches to that month. | | none |
| Today cell | Accent fill, ink text, only while the current month shows | Select | | |
| Empty popup area | | Nothing | | |

Esc closes the popup. Super+N or a click on the clock closes it. The selection resets on close. Month navigation repaints the popup only, never the rail.

## Dashboard

| Item | Spec |
|---|---|
| Open | Click the status chevron; Super+S. |
| Close | Same trigger; Esc (after closing any detail); calendar opening. |
| Position, size | Right of the rail, bottom-anchored. 332 px wide, 14 px padding, 8 px gaps, height fits content, scaled down proportionally when taller than the output. Only present tiles take space. |
| Content, top to bottom | Toggle tile grid; slider rows; media card; notifications row. No clock, no calendar, no System row (power and session actions belong to a separate surface, not this dashboard). |
| Empty state | No present control: the dashboard still opens (same trigger, same Esc) and shows one 36 px glass note, "No controls available". It never resizes the layer surface differently from the populated case. |
| Narrow outputs | Below 734 px an inline detail covers the top of the dashboard body; the glass grows to 178 px only while it is open. |

### Toggle tile grid

Two columns, 52 px tiles, 14 px corners. A lone last tile spans the full width. Tile: 28 px icon square (accent-soft fill and accent icon when on, neutral when off), title 13 px, state 11 px text-2, chevron when a detail exists. Tiles: Wi-Fi, Ethernet, VPN, Bluetooth, Do not disturb. Night light: absent (no backend).

| Tile | Body click | Chevron click | Right or Enter on tile | Details |
|---|---|---|---|---|
| Wi-Fi | Toggle Wi-Fi | Network list | Network list | State: connected SSID or Off |
| Ethernet | Open Ethernet info | Same | Same | No toggle (no cable control). State: Connected, Disconnected |
| VPN | VPN list | VPN list | VPN list | State: active profile name or Off. Toggling a profile happens in the list. No profiles: tile absent |
| Bluetooth | Toggle adapter power | Device list | Device list | State: On, Off, or connected device name |
| Do not disturb | Toggle | none | none | State: On, Off |

Space or Enter on a focused tile = body click. Hover tint 9 %.

### Slider rows

Volume and brightness, 44 px rows: icon button, 6 px track with 14 px knob, percent text. Volume adds a chevron for outputs.

| Element | Input | Result |
|---|---|---|
| Icon | Click | Volume: mute toggle. Brightness: none |
| Track | Click or drag | Set level to pointer position, live while dragging, clamp 0..100 |
| Track | Scroll | ±5 % per notch (later) |
| Track | Left/Right keys when focused | ±5 % (later: now only via pointer; focus is per row, Enter toggles mute) |
| Volume chevron | Click | Output list detail |
| Percent text | none | |

### Media card

Shown while an MPRIS player exists. 64 px card: 40 px art square (generic note icon until art is provided by the service), title (13 px), player or artist line (11 px), previous, play or pause, next buttons.

| Element | Click | Notes |
|---|---|---|
| Card body, art, title | Open full title detail (paged long titles) | existing detail |
| Play/pause | Toggle playback | |
| Previous, next | Skip | later: needs MPRIS `Previous`/`Next` calls |

### Notifications row

44 px row: bell icon, summary of the newest open notification or "No notifications", count badge later.

| Input | Result |
|---|---|
| Click | Notification list detail |
| Chevron | Same |

## Detail views

Placement: popup right of the anchoring dashboard tile when the output has room (>= 734 px), else inline over the dashboard body with a back chevron row at its top. Rail-icon popups use the same content. All details: Esc or back goes up one level, click empty area does nothing, opening another tile replaces it.

| View | Content | Row click | Extra | Status |
|---|---|---|---|---|
| Wi-Fi | Title + switch; networks sorted by strength, signal icon, lock icon on secured; active one with a check | Connect (open or saved profile) | Secured and unsaved: password prompt row (typed text, Enter connects, Esc cancels) | now (list), later (prompt) |
| Ethernet | Rows: Interface, State, IPv4 address, Gateway, DNS, Speed, MAC where NetworkManager reports them | none | Rows copy nothing | now |
| VPN | Profiles; active one checked | Toggle that profile | | now |
| Bluetooth | Switch + connected devices | none | Pair new device: later (needs BlueZ discovery calls) | now (list), later (pair) |
| Sound | Outputs, active one checked | Make default | Inputs, per-app volume: later (needs PipeWire sources and streams) | now (outputs) |
| Brightness | Level text | none | | now |
| Notifications | Open entries: summary, body, actions (Reply, custom, Mark read), Do not disturb switch row | Action runs; Reply opens inline entry | Clear all: later | now |
| Media | Full title text, paged with Up/Down | none | | now |

## Keyboard (dashboard)

| Key | Result |
|---|---|
| Up / Down / Tab | Move focus through tiles, sliders, rows in visual order, wrapping at the end |
| Left / Right | Right: open detail of the focused item. Left: previous item (existing) |
| Enter / Space | Body click of the focused item |
| Esc | Close detail, then dashboard |

Super+S dashboard, Super+N calendar. Details: Up/Down moves the selected row, Enter chooses.

## Implementation notes

- `Origin::Clock` from wm (Super+N) opens the calendar popup, not the dashboard. Protocol unchanged.
- Calendar state (shown month, selected day) lives in the panel screen state, reset on close.
- Right click and scroll on rail icons, media skip, Wi-Fi password, pairing and per-app volume are `later`; each needs a service API listed in the table above.
