# Panel

Standalone `panel` owns the rail/drawer, never dock auth/credential prompts. Shared controls activate on release inside the target, cancel outside; use drag/text cursors.

Rail: left, 72 logical px reserved, square corners. Frosted popovers: 8 px gap, 12 px radius; menus opaque. Settings/defaults: [`config.defaults.panel-settings`](behavior-config.md#panel-settings).

## Tray and status layout
- StatusNotifier: active/attention only, no passive/hidden. Keep symbolic/full-color art, priority order, offline preferences. Activate/secondary activate, scroll, menus. Existing watcher wins; no XEmbed.
- Drag to reorder; clock menu manages hidden/overflow IDs, even if all hidden. No items and no hidden IDs: no right-click popup or "Right-click for tray" tooltip. Save preferences. One column up to five items/indicators, then two; anchor clock/dashboard.
- Muted default mic: persistent crossed-mic indicator beside layout label (danger color, "Microphone muted · Click to unmute"). Click unmutes; hide when unmuted. Counts toward two columns.

## Tooltips
- Rail tooltips: dashboard glass, 12 px radius/insets, border/shadow, tile-title/caption type, ease in/out. Only useful info (running app title, VPN name, date, readings); none for stopped apps/empty info.

## Configuration and dock
- Reload panel/theme in place; warn invalid values. Launch desktop entries independently with activation tokens. Persist pin/order changes.
- Pin/unpin/reorder installed apps, local desktop entries, executables, AppImages via menus/drag. Keep other config; preview insertion, reject invalid offers.
- Icon priority: toplevel, desktop entry, AppImage art, icon theme, letter. Group running windows with pin; activate/cycle or open new via menu.

## Window previews and launch feedback
- Hover running tile 500 ms: live aspect-fit previews, title/icon/close. Stay open across gap (300 ms dismissal), scroll, keyboard select, Escape. Activate switches workspace/output, restores/raises.
- Trusted panel child only captures thumbnails; no share indicator. Update visible previews on damage.
- Peek: hover/keyboard-select partly covered window on shown workspace. Fade overlapping windows above it to 8% opacity, draw target in place on top at full opacity. Keep real stacking/focus/geometry. `focus` motion (150 ms, ease), retarget current opacity, cross-fade cards without snaps. Leave card/popup or close: restore exact frame. Activate raises target, covers keep fading back below. No peek for fullscreen/minimized/other-workspace/uncovered windows. Trusted panel only (`wm_panel_v1.peek`), disconnect ends peek. Peeked windows bypass occlusion culling, hidden-surface suspension and direct scanout. No frames after peek ends.
- Keep minimized windows; hollow indicator if all minimized. Launch feedback uses activation/startup IDs, else app identity. Stop at first map or 10 s; remove temporary tiles on timeout.
- `panel = off` or `enabled = no` stops companion; other edits keep PID. Unmanaged notification daemons have no Stilra history.

## Dashboard and system popovers
Full dashboard contract; load the affected section for scoped work.

### Dashboard basics
- Chevron/Super+S opens Dashboard; indicators open anchored service popovers. Same source/Escape dismisses (nested dropdown first). Reverse current motion; respect reduced motion.
- Wi-Fi, Ethernet, VPN, Bluetooth, sound, brightness, notifications, battery, media from service owners. Distinguish active choices, unavailable readings, security/trust/connection status; sync controls on device changes.
- Dashboard column 388 logical px (glass 416; popovers 384): fit device names, sliders, percent. Always show output/default-source mic sliders together at top; mic icon mutes, hidden without input.
- Default output/input first in each section. Changes slide rows (200 ms, reduced motion instant, frame-paced, no idle frames). Overflow: thin scrollbar/edge fades.
- Wheel scrolls card list. Slider takes wheel only without overflow, or after pointer rests on row 500 ms and no list scroll for 300 ms. Never turn scrolling into volume change.
- Dashboard: battery/CPU/physical RAM %, sample on demand; dash if unknown. Battery estimates from UPower.

### Network and VPN
- VPN: on global connectivity after login, reconnect last user-enabled VPN unless already active (NetworkManager autoconnect/secondaries). User disconnect forgets VPN; failure uses secret agent. Re-arm on NetworkManager restart.

### Sound and media
- Sound: device/app controls; rail icon opens full Devices/Applications menu (no compact slider/collapse chevron), wheel steps volume. Media: transport, activate card to focus identifiable player window. Reveal full long names on hover/focus.

### Calendar
- Clock/Super+N opens Calendar (close Dashboard first): month/day navigation, optional ISO weeks, keyboard focus, Today/Home, Escape/outside dismiss. Keep day-grid focus across months; restore opener focus.
