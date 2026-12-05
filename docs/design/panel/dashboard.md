# Panel dashboard, calendar, status group: interaction design

Scope: rail status group, rail clock, calendar popup, dashboard drawer, detail views. Rail workspaces, dock and mode chip: `rail.md`. Visual tokens: `README.md`. Status column: `now` = built by this slice, `later` = needs a backend or protocol not present, specified so the hook is stable.

Terms. Rail: 72 px strip. Dashboard: the drawer (332 px glass, 8 px right of the rail, bottom-anchored, height fits content). Detail card: inline card inside the dashboard under its row. Popup: `xdg_popup` child of the layer surface, 10 px right of its anchor, 12 px notch aimed at the anchor (calendar, workspace, app menu). Surface stack, innermost first: detail card, calendar or dashboard.

## Global rules

| Situation | Result |
|---|---|
| Click empty area inside a popup or the dashboard glass | Nothing. Stays open. |
| Click on the rail while a popup or the dashboard is open | Acts on the rail control as usual. Opening another popup replaces the current one. |
| Click outside | Dismisses the dashboard or popup. Outside clicks reach the other client when the popup has no grab. |
| Esc | Closes the innermost surface: detail, then calendar or dashboard. Never skips a level. |
| Same trigger again (click the same rail control or Super key) | Closes the surface it opened. |
| Pointer leaves a popup | Stays open (no leave timer). Workspace previews are the only hover popups (rail.md). |
| Opening the calendar while the dashboard is open | Dashboard closes first; one big surface at a time. The calendar replaces it. |
| Opening the dashboard while the calendar is open | Calendar closes. |
| Hidden hardware or service | Control and tile absent, no placeholder, rest repacks. Open detail of a vanished device closes. Live, no restart. |
| Nested mode (wm inside a window) | Same behavior. Layout uses the nested output size. Detail cards are always inline. Calendar popup constrained to the output: slides on Y, flips to the dashboard-width column when no room on the right. |
| Keyboard focus | Surfaces take keyboard on demand when opened by key or click. Focus ring (2 px accent, 2 px gap) shows only for keyboard-driven focus. |

## Rail status group

One cell per present service, vertical, 28 px hit height. Order: Wi-Fi, Ethernet, VPN, Bluetooth, volume, brightness, notifications, battery, media, keyboard layout, chevron.

| Element | Hover | Left click | Right click | Scroll | Status |
|---|---|---|---|---|---|
| Wi-Fi icon | Hover tint; tooltip later | Dashboard, Wi-Fi card open | Toggle Wi-Fi on/off | none | now |
| Ethernet icon | tint | Dashboard, Ethernet card open | none | none | now |
| VPN icon | tint | Dashboard, VPN card open | Toggle the active VPN profile, else the first | none | now |
| Bluetooth icon | tint | Dashboard, Bluetooth card open | Toggle adapter power | none | now |
| Volume icon | tint | Dashboard, Sound card open | Mute toggle | Up/down: volume ±5 % per notch, clamp 0..100 | now |
| Brightness icon | tint | Dashboard | none | Up/down: ±5 % | now |
| Notifications icon | tint | Dashboard, notifications card open | Toggle Do not disturb | none | now |
| Media icon | tint | Track title popup, Up/Down change page | none | none | now |
| Battery icon | tint | Dashboard (header shows percent) | none | none | now |
| Keyboard layout | tint | Cycle to the next layout | none | none | now |
| Chevron | tint | Opens or closes the dashboard | none | none | now |
| Rail clock | tint | Opens or closes the calendar popup | none | none | now |

### Status group look

| Part | Spec |
|---|---|
| Container | One neutral card (card token, 14 px corners), full rail inner width (56 px), 6 px padding. Not accent filled: accent only marks state. |
| Icons | One size: 18 px glyph centered in a 28 x 28 hit cell, 2 px gap between cells. Same stroke weight everywhere. |
| Icon colors | Active or connected: accent text. Off, disconnected: text-3. Never accent fill on the card. |
| Volume | Speaker icon only, no percent text. Level shows as a 2 px arc ring around the icon (accent over track), so the narrow rail never truncates text. Muted: slash icon, no ring. |
| Media | Play or pause icon only, no title text. Playback position: same ring style when the player reports length; no ring otherwise. The click popup wraps the track title in pages of three lines. |
| Brightness | Sun icon with the same ring. |
| Battery | Battery glyph with fill level; percent only in its detail. Low (< 15 %, not charging): danger color. |
| Notifications | Bell; unread: 6 px accent dot top-right of the cell. |
| Keyboard layout | Centered short name (up to three characters, e.g. `us` or `de`). Hidden unless wm has multiple configured layouts. |
| Divider | 1 px separator line, 24 px wide, between network group (Wi-Fi, Ethernet, VPN, Bluetooth) and level group (volume, brightness, notifications, battery, media). |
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
| Empty popup area | | Clear the day selection | | |

Escape, a click on the clock or a click outside closes the popup and clears the selection. Month navigation repaints the popup only.

## Dashboard

| Item | Spec |
|---|---|
| Open | Click the status chevron; Super+S; left click on a rail status icon (opens with that control's card expanded). |
| Close | Same trigger; Esc (after closing an open card); calendar opening. |
| Position, size | Right of the rail, bottom-anchored. 332 px wide, 14 px padding, 8 px gaps, height fits content and animates with the card, scaled down proportionally when taller than the output. Only present controls take space. |
| Content, top to bottom | Header; slider rows; toggle grid; media card; notifications row. The open detail card sits directly under its row. No clock, no calendar. |
| Empty state | No present control and no battery: one 36 px note, "No controls available". |

### Header

32 px row. Left: battery pill (battery glyph + `72 %`, card fill, danger color below 15 % while discharging), only with a battery. Right: round 32 px Lock and Power buttons for installed helpers. Actions close the drawer and ask wm to start the lock screen or power menu. No battery and no buttons: no header.

### Slider rows

Volume, then brightness. 40 px, no card: round 32 px icon button left, full-width 6 px track with 16 px knob, no percent text. Volume adds a round chevron button at the right end.

Brightness uses the hardware backlight when available. Without a backlight, the row uses wm's SDR output brightness (10–100 %).

| Element | Input | Result |
|---|---|---|
| Icon | Click | Volume: mute toggle. Brightness: none |
| Track | Click or drag | Set level to pointer position, live while dragging |
| Track | Scroll | ±5 % per notch |
| Volume chevron | Click | Sound card under the row |

### Toggle grid

Two columns of 148 x 52 px pills (radius 26); a lone last tile spans the row. Icon 18 px, title 13 px, subtitle 11 px. On: accent fill, ink text. Off: card fill.

| Tile | Left part | Chevron part | Subtitle |
|---|---|---|---|
| Wi-Fi | Toggle Wi-Fi | Wi-Fi card | Connected SSID, Not connected, Off |
| Ethernet | Disconnect the active wired connection, or activate a wired profile | Ethernet card | Connected, Disconnected |
| VPN | Toggle the active profile, else bring the first up | VPN card | Active profile name or Off |
| Bluetooth | Toggle adapter power | Bluetooth card | Connected device, On, Off |
| Do not disturb | Toggle (single pill, no chevron) | none | On, Off |
| Night light | Toggle wm night light (single pill) | none | On, Off, Scheduled |

Split tiles show a 1 px divider before the 36 px chevron part. Chevron points down while closed, up while its card is open. Hover tint 9 %. Space or Enter on a focused tile = left part; Right = chevron.

Scheduled uses the active tile fill even outside the night period. Toggling sets a manual override until wm reloads its config.

### Media card, notifications row

Media (only with an MPRIS player): 60 px card, 36 px art square, title, player line, previous, play or pause, next. Notifications: 48 px card, bell square, newest open summary or "No notifications"; the whole row opens the notifications card.

## Detail cards

Accordion: a chevron opens a full-width card (card fill, radius 18) directly under that row and pushes the rows below down; one card at a time, opening another closes the current one, the same chevron or Esc closes it. Height animates 180 ms ease-out (jumps under `WM_TEST_ANIMATIONS=off`, divided by `WM_TEST_TIME_SCALE`). No separate floating detail surface. Card layout: 56 px header (36 px round icon, accent when on; 15 px title; switch at the right where meaningful), list rows 36 px (sections 28 px, app sliders 40 px), at most 216 px of rows then the list scrolls with the selection, 8 px bottom. No bottom link row: no settings target exists.

| Card | Switch | Rows | Row click | Status |
|---|---|---|---|---|
| Wi-Fi | Wi-Fi on/off | Networks strongest first: signal bars, lock on secured, check on the connected one. New networks list in place | Connect (open or saved); secured unsaved: password field inline under the row (Enter connects, Esc cancels) | now |
| Bluetooth | Adapter power | Start/stop discovery, known devices with pairing and connection state, and a trust control for each paired device | Pair an unpaired device, connect a paired device, or disconnect a connected device. Trust and Remove trust update the device's BlueZ trust flag | now |
| Sound | none | Outputs and inputs (check on defaults), default input volume and mute, then "Applications" with app icon, name, volume and mute per stream. App icons use `application.icon_name`, binary name or an initial | Make an output or input default. Track click sets volume and wheel steps by 5 percentage points. Rows update from Pulse subscription events | now |
| VPN | none | Profiles, check on active | Toggle profile | now |
| Ethernet | none | Interface, State, IPv4, Gateway, DNS, Speed, MAC | none | now |
| Notifications | Notifications shown (off = Do not disturb) | Per open entry: summary, body, actions, Mark read; Clear all with two or more | Action runs (NotificationClosed reason 2 on Mark read and Clear all); Reply opens an inline field | now |

Bluetooth discovery runs until stopped, the adapter powers off, or BlueZ releases the session. Pairing prompts appear under the device. Match the displayed passkey and choose OK or press Enter to confirm. For PIN or passkey entry, type the requested value and submit it the same way. Cancel or Esc rejects the request. When the panel displays a passkey for entry on the device, complete entry there.

Sound lists microphone sources and skips output monitors. Sound remains available with a microphone and no default output.

Empty lists use one muted text line. Rows tint under the pointer or keyboard selection. The slider handle shows a ring in the theme focus color while it has keyboard focus.

## Keyboard (dashboard)

| Key | Result |
|---|---|
| Tab / Shift+Tab | Move focus forward or backward through controls, including sliders. An open card takes focus through its selectable rows |
| Up / Down | Move selection, or raise/lower a focused slider by 5 percentage points |
| Left / Right | Lower/raise a focused slider by 5 percentage points. Right opens the card on other controls |
| Shift+Right | Open Sound when the output slider has focus |
| PageUp / PageDown | Raise/lower a focused slider by 10 percentage points |
| Home / End | Set a focused slider to its minimum/maximum |
| Enter / Space | Focused row's left part; in a card, the selected row's action or its slider's mute button. Enter submits a pairing prompt |
| Esc | Close the inline field, then the card, then the dashboard |

Super+S dashboard, Super+N calendar.

## Implementation notes

- `Origin::Clock` from wm (Super+N) opens the calendar popup, not the dashboard. Protocol unchanged.
- Calendar state (shown month, selected day) lives in the panel screen state, reset on close.
- The selection follows its row by label when the list reorders.
- Bottom anchoring: rows above an opening card move up, rows below stay.
