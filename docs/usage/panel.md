# Panel

The dock shares the panel’s [live blur](display.md#appearance). Panel cards use
`popover` unless you set `glass`.

## Monitors

Each [monitor](monitors.md) has a panel, unless `outputs` in `panel` names `primary` or monitors such as `DP-1`.

## Dock

Click to launch or switch windows. Right-click or drag to pin, unpin or reorder.
[Configure](configuration.md) dock entries, clock format and appearance in `panel`.

The icon bounces at least once, every 800 ms until a window opens or 10 seconds pass.

## Window previews

Hover running apps for live previews. Select one to focus or restore it.
Scrolling updates the hovered card. Keyboard selections stay visible.
Indicators show apps starting.

## System controls

**Mod+S** opens system controls. The clock includes suspend time.
**Mod+N** opens the calendar. Selected dates persist across months.
Escape closes popovers. Click the clock or indicator to reopen.

Wi-Fi shows profiles compatible with each adapter. Manual VPN choices end startup reconnect. Bluetooth keeps the scanning adapter selected during discovery.

Scroll notification history by wheel or touchpad. **Clear all** stays visible. Keyboard navigation reveals focused actions and replies.

Panel and keyboard share the first usable backlight by name. The panel shows observed, the overlay requested brightness. The slider is absolute. Brightness and microphone steps accumulate even on coarse devices. Media refreshes preserve newer signals. Keyboard seeks accumulate until playback feedback arrives or two seconds pass without another seek.

Hover or focus Ethernet details for **Copy**. On focus, use **Enter**, **Space** or **Ctrl+C**.

## ZeroTier

The ZeroTier mark shows when installed, even if stopped or disabled.
The switch never changes boot settings. Authorization may be required.
**Running** means status is unavailable. Check CLI or [NixOS status access](nix.md#nixos).

With CLI access, **Join network** accepts a 16-digit hexadecimal network ID.
Membership may require approval.

Select a connected network to check authorization and copy **My virtual IP**.
**Network and device IDs** has both identifiers. **Other members** lists
[authorized devices](zerotier-directory.md) except yours, including offline devices.
[Rows](zerotier-names.md) show name, presence and address. Select a device for its ID.

Otherwise **Observed addresses** shows cached IPs, possibly stale.
Hover or focus **Virtual IP** to reveal **Copy**. Escape goes back.

## Tray

Scroll menus or use arrows. Left-click opens the menu of apps without another action. Bursts share one refresh.

Drag indicators to reorder. Manage hidden items in the clock menu. Click the crossed microphone to unmute the default input.

Popovers and menus animate height changes unless dock motion is off.
