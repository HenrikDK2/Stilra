# Panel

Standalone `panel` owns the rail and drawer. Exclude authentication/credential prompts from dock. Use shared release-to-activate controls, cancel when leaving target, and provide appropriate drag/text cursors.

Rail: left, 72 logical px, square corners and reserved width. Adjacent frosted popovers use 8 px gap and 12 px radius; menus are opaque.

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
- Show active/attention StatusNotifier items, not passive or hidden IDs. Preserve symbolic/full-color artwork, priority order and offline preferences. Support activation, secondary activation, scroll and menus; existing watcher wins. No XEmbed.
- Drag to reorder; clock context menu manages hidden/overflow IDs even when all hidden. With no tray items and no hidden IDs, right-click on the clock does nothing (no empty popup) and its tooltip omits "Right-click for tray". Save preferences. Single column until more than five items/indicators, then two; keep clock and dashboard anchored.
- While the default microphone is muted, a persistent crossed-microphone status indicator (danger color, tooltip "Microphone muted · Click to unmute") sits beside the layout label; clicking it unmutes, and it disappears when unmuted. It counts toward the two-column rule.

## Tooltips
- Rail tooltips use the dashboard popover surface (glass, 12 px radius, border, shadow, 12 px insets, tile-title/caption type), and ease in and out. Only informative ones show: running app title, VPN name, date, readings; a dock app that is not running, or any item with nothing to say, shows none.

## Configuration and dock
- Reload shared panel/theme settings in place; invalid values warn. Launch desktop entries independently with activation tokens. Pins and order persist across restarts.
- Pin/unpin and reorder installed apps, local desktop entries, executables and AppImages via menus or drag. Preserve other config; use insertion preview and reject invalid offers.
- Prefer toplevel icon, desktop entry, AppImage artwork, then icon theme and letter fallback. Group running windows with matching pin; activate/cycle them or open new windows from menu.

## Window previews and launch feedback
- Hover running tile for 500 ms to show live aspect-fit previews with title, icon and close control. Keep popup open across gap (300 ms dismissal), support scrolling, keyboard selection and Escape. Activation switches workspace/output, restores and raises window.
- Authorize thumbnail capture only for trusted panel child; no share indicator. Update visible previews on damage.
- Peek: hovering (or keyboard-selecting) a card whose window is on a shown workspace and partly covered fades every window above it that overlaps it to 8% opacity, then shows it in place on top at full opacity; stacking, focus and geometry stay real. Fades use the `focus` motion (150 ms, ease), retarget from the current level (hover A, B, out never snaps) and cross-fade between cards. Leaving the card or popup, or closing it, restores the frame exactly. Activation raises the window while peeked: the covers keep fading back below it. Fullscreen, minimized, other-workspace windows and windows nothing covers do not peek. Only the trusted panel (`wm_panel_v1.peek`) can peek; it ends when the panel disconnects. Peeked windows leave occlusion culling, hidden-surface suspension and direct scanout while peeked; an ended peek costs no frames.
- Keep minimized windows in dock; all-minimized indicator is hollow. Launch feedback follows activation/startup IDs with app identity fallback; stop at first map or after 10 s. Temporary tiles disappear on timeout.
- `panel = off` or `enabled = no` stops companion; edits otherwise retain PID. Show unavailable history for unmanaged notification daemons.

## Dashboard and system popovers
- Chevron/Super+S opens Dashboard; individual indicators open anchored service popovers. Same source/Escape dismisses, nested dropdown closes first. Reverse in-progress motion and respect reduced motion.
- Show Wi-Fi, Ethernet, VPN, Bluetooth, sound, brightness, notifications, battery and media from their service owners. Distinguish active choices, unavailable readings, security, trust and connection status. Keep controls synchronized as devices change.
- VPN: after login, once NetworkManager reports global connectivity, bring up the VPN the user last switched on unless a VPN is already active (NetworkManager autoconnect or secondaries). A user disconnect forgets it; failures use the secret agent prompt. Re-arm when NetworkManager restarts.
- Sound exposes device and application controls; its rail icon opens the full Devices/Applications menu directly (no compact slider or collapse chevron), and the wheel over the icon still steps volume; Media exposes transport and focuses identifiable player window on card activation. Long names reveal full text on hover/focus.
- Dashboard column is 388 logical px wide (glass 416; popovers 384) so typical device names fit beside slider and percent. Output and microphone (default source) sliders sit together at the top, always visible; the microphone icon mutes, hidden without an input.
- Devices list puts the default output and default input first in their sections; a change slides rows (200 ms, instant under reduced motion, frame-paced, idle once settled). Overflowing lists show a thin scrollbar and edge fades.
- Wheel over the card scrolls its list. A card slider takes the wheel only when the list does not overflow, or when the pointer has rested on that row 500 ms and no list scroll happened in the last 300 ms; a scroll gesture never turns into a volume change.
- Dashboard shows battery, CPU and physical RAM percentages, sampled only as needed; unknown readings use a dash. Battery estimates come from UPower.
- Clock/Super+N opens Calendar with month/day navigation, ISO week option, keyboard focus, Today/Home and Escape/outside dismissal. Preserve day-grid focus across months and return focus to opener. Dashboard closes before Calendar opens.
