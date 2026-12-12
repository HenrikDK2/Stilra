# Panel

Standalone `panel` owns rail/drawer. Exclude auth/credential prompts from dock. Shared release-to-activate controls cancel outside target; use drag/text cursors.

Rail: left, 72 logical px reserved, square corners. Frosted popovers: 8 px gap, 12 px radius; menus opaque.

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
    mic-mute-sound = yes       # yes | no: play a sound when the microphone is muted or unmuted (key or panel)
    do-not-disturb = no        # yes | no
    enabled   = yes             # no: wm does not start the panel; `panel = off` at top level does the same
}
```

## Tray and status layout
- Active/attention StatusNotifier items only (no passive/hidden). Preserve symbolic/full-color art, priority order, offline preferences. Activate/secondary activate, scroll, menus; existing watcher wins. No XEmbed.
- Drag reorder; clock context menu manages hidden/overflow IDs even if all hidden. No items and no hidden IDs: no right-click popup or "Right-click for tray" tooltip. Persist preferences. One column up to five items/indicators, then two; clock/dashboard stay anchored.
- Muted default mic: persistent crossed-mic indicator beside layout label (danger color, "Microphone muted · Click to unmute"). Click unmutes; hide when unmuted. Counts toward two columns.

## Tooltips
- Rail tooltips: dashboard glass, 12 px radius/insets, border/shadow, tile-title/caption type, ease in/out. Show useful info (running app title, VPN name, date, readings); none for stopped apps/empty info.

## Configuration and dock
- Reload panel/theme in place; warn invalid values. Independent desktop entry launches with activation tokens. Persist pins/order.
- Pin/unpin/reorder installed apps, local desktop entries, executables, AppImages via menus/drag. Preserve other config; preview insertion, reject invalid offers.
- Icon priority: toplevel, desktop entry, AppImage art, icon theme, letter. Group running windows with pin; activate/cycle or open new via menu.

## Window previews and launch feedback
- Hover running tile 500 ms: live aspect-fit previews, title/icon/close. Stay open across gap (300 ms dismissal), scroll, keyboard select, Escape. Activate switches workspace/output, restores/raises.
- Only trusted panel child may capture thumbnails; no share indicator. Visible previews update on damage.
- Peek: hover/keyboard-select a partly covered window on a shown workspace. Fade overlapping windows above it to 8% opacity; draw target in place on top, full opacity. Real stacking/focus/geometry unchanged. Use `focus` motion (150 ms, ease), retarget current opacity, cross-fade cards without snaps. Leaving card/popup or closing restores exact frame. Activate raises target; covers keep fading back below it. No peek for fullscreen/minimized/other-workspace/uncovered windows. Only trusted panel (`wm_panel_v1.peek`) can peek; disconnect ends peek. While peeked, exclude from occlusion culling, hidden-surface suspension and direct scanout. No frames after peek ends.
- Keep minimized windows; hollow indicator if all minimized. Launch feedback uses activation/startup IDs, else app identity. End at first map or 10 s; remove temporary tiles on timeout.
- `panel = off` or `enabled = no` stops companion; other edits keep PID. History unavailable for unmanaged notification daemons.

## Dashboard and system popovers
- Chevron/Super+S opens Dashboard; indicators open anchored service popovers. Same source/Escape dismisses (nested dropdown first). Reverse current motion; respect reduced motion.
- Wi-Fi, Ethernet, VPN, Bluetooth, sound, brightness, notifications, battery, media from service owners. Distinguish active choices, unavailable readings, security/trust/connection status. Sync controls on device changes.
- VPN: on global connectivity after login, reconnect last user-enabled VPN unless already active (NetworkManager autoconnect/secondaries). User disconnect forgets; failure prompts secret agent. Re-arm on NetworkManager restart.
- Sound: device/app controls; rail icon opens full Devices/Applications menu (no compact slider/collapse chevron), wheel steps volume. Media: transport, activate card to focus identifiable player window. Reveal long names on hover/focus.
- Dashboard column 388 logical px (glass 416; popovers 384): fit device names, sliders, percent. Always show output/default-source mic sliders together at top; mic icon mutes, hidden without input.
- Default output/input first in each section. Changes slide rows (200 ms, reduced motion instant, frame-paced, no idle frames). Overflow: thin scrollbar/edge fades.
- Card wheel scrolls list. Slider takes wheel only if no overflow, or pointer rests on row 500 ms and no list scroll in last 300 ms. Never turn a scroll gesture into volume change.
- Dashboard: battery/CPU/physical RAM %, sample on demand; dash if unknown. Battery estimates from UPower.
- Clock/Super+N opens Calendar (close Dashboard first): month/day navigation, optional ISO weeks, keyboard focus, Today/Home, Escape/outside dismiss. Keep day-grid focus across months; restore opener focus.
