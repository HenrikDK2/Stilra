# Panel

Standalone `panel` owns rail/drawer. No auth/credential prompts in dock. Shared release-to-activate controls cancel outside target; drag/text cursors.

Rail: left, 72 logical px reserved, square corners. Frosted popovers: 8 px gap, 12 px radius; menus opaque. [Panel settings](behavior-config.md#default-panel-and-theme-settings).

```
panel {
    # font    = Inter           # optional UI family, .ttf or .otf
    mono      = Noto Sans Mono
    clock     = 24h
    week      = iso             # ISO calendar weeks
    dock      = Alacritty firefox files # default file manager prefers files
    icon-theme = Papirus-Dark
    tray      = yes             # StatusNotifier tray in Stilra session
    tray-hidden = ""
    tray-order = ""
    mic-mute-sound = yes       # cue on user toggle (key or panel)
    do-not-disturb = no
    enabled   = yes
}
```

## Tray and status layout

- StatusNotifier: active/attention only, no passive/hidden. Keep symbolic/full-color art, priority order, offline preferences. Activate/secondary activate, scroll, menus. Existing watcher wins; no XEmbed.
- Tray menus allow eight pages including the root. Each page keeps up to 128 rows, 1 MiB of decoded icons and 2 MiB of scaled artwork. Labels stop at 512 bytes and icon names over 255 bytes are ignored. Back remains available at the depth limit.
- Drag to reorder; clock menu manages hidden/overflow IDs, even if all hidden. No items/hidden IDs: no right-click popup or "Right-click for tray" tooltip. Save preferences. One column up to five items/indicators, then two; anchor clock/dashboard.
- Muted default mic: persistent crossed-mic indicator beside layout label (danger color, "Microphone muted · Click to unmute"). Click unmutes; hide when unmuted. Counts toward two columns.

## Tooltips

- Rail tooltips: dashboard glass, 12 px radius/insets, border/shadow, tile-title/caption type, ease in/out. Only useful info (running app title, VPN name, date, readings); none for stopped apps/empty info.

## Configuration and dock

- Reload panel/theme in place; warn invalid values. Launch desktop entries independently with activation tokens. Save pins/order.
- Pin/unpin/reorder installed apps, local desktop entries, executables, AppImages via menus/drag. Keep other config; preview insertion, reject invalid offers.
- Icon priority: toplevel, desktop entry, AppImage art, icon theme, letter. Group running windows with pin; activate/cycle or open new via menu.

## Window previews and launch feedback

- Hover running tile 500 ms: live aspect-fit previews, title/icon/close. Stay open across gap (300 ms dismissal), scroll, keyboard select, Escape. Activate switches workspace/output, restores/raises.
- Trusted panel child only captures thumbnails; no share indicator. Update visible previews on damage.
- Peek: hover/keyboard-select partly covered window on shown workspace. Fade overlapping windows above it to 8% opacity, draw target in place on top at full opacity. Keep real stacking/focus/geometry. `focus` motion (150 ms, ease), retarget current opacity, cross-fade cards without snaps. Leave card/popup or close: restore exact frame. Activate raises target, covers keep fading back below. No peek for fullscreen/minimized/other-workspace/uncovered windows. Trusted panel only (`wm_panel_v1.peek`), disconnect ends peek. Peeked windows bypass occlusion culling, hidden-surface suspension and direct scanout. No frames after peek ends.
- Keep minimized windows; hollow indicator if all minimized. Launch feedback: activation/startup IDs, else app identity. Stop at first map or 10 s; remove temporary tiles on timeout.
- `panel = off` or `enabled = no` stops companion; other edits keep PID. History unavailable for unmanaged notification daemons.

## Dashboard and system popovers

- Chevron/Super+S opens Dashboard; indicators open anchored service popovers. Same source/Escape dismisses (nested dropdown first); reverse current motion, respect reduced motion.
- Wi-Fi, Ethernet, VPN, Bluetooth, sound, brightness, notifications, battery, media from service owners. Distinguish active choices, unavailable readings and security/trust/connection status; sync controls on device changes.
- Keep up to 64 MPRIS players. Display titles up to 1024 bytes and 16 artists up to 256 bytes each. Ignore desktop IDs over 255 bytes and artwork URLs or track paths over 4096 bytes.
- VPN: on global connectivity after login, reconnect last user-enabled VPN unless already active (NetworkManager autoconnect/secondaries). User disconnect forgets VPN; failure uses secret agent. Re-arm on NetworkManager restart.
- Network notifications use [normal delivery](behavior-surfaces.md#notifications). Announce VPN and WireGuard activation, unexpected loss and failed attempts. For internet, report only unexpected loss or failure. Omit profile and network names. Ignore initial state, restarts, manual disconnects, and brief handoffs. Combine related failures.
- Sound: device/app controls; rail icon opens full Devices/Applications menu (no compact slider/collapse chevron), wheel steps volume. Media: transport and seeking within recordings; activate card to focus an identifiable player window. Reveal full long names on hover/focus.
- Dashboard column 388 logical px (glass 416; popovers 384): fit device names, sliders, percent. Always show output/default-source mic sliders together at top; mic icon mutes, hidden without input.
- Default output/input first in each section. Changes slide rows (200 ms, reduced motion instant, frame-paced, no idle frames). Overflow: thin scrollbar/edge fades.
- Wheel scrolls card list. Slider takes wheel only without overflow, or after pointer rests on row 500 ms and no list scroll for 300 ms. Never turn scrolling into volume change.
- Dashboard: battery/CPU/physical RAM %, sample on demand; dash if unknown. Battery estimates from UPower.
- Clock/Super+N opens Calendar (close Dashboard first): month/day navigation, optional ISO weeks, keyboard focus, Today/Home, Escape/outside dismiss. Keep day-grid focus across months; restore opener focus.
