# Panel

The dock, system controls, ZeroTier and tray. The dock shares the panel’s [live blur](display.md#appearance). Panel cards use
`popover` unless you set `glass`.

## Dock

Click to launch or switch windows. Right-click or drag to pin, unpin or reorder.
[Configure](configuration.md) dock entries, clock format and appearance in `panel`.

The icon lifts 4 px as the tile pulses every 800 ms. The first bounce always
finishes. It repeats until a window opens or 10 seconds pass.

## Window previews

Hover running apps for live previews. Select to focus or restore across workspaces.
Scrolling updates the hovered card. Keyboard selections stay visible.
Indicators show apps starting.

## System controls

**Mod+S** opens system controls. The clock includes suspend time.
**Mod+N** opens the calendar. Selected dates persist across months.
Escape closes popovers. Click the clock or indicator to reopen.

Wi-Fi shows the profiles each adapter supports. Choosing a VPN by hand ends the reconnect at startup.

Scroll the notification history by wheel, touchpad or keyboard; **Clear all** stays visible.

The slider and keys use the first usable backlight by name. Repeated keyboard seeks add up until playback catches up or two seconds pass.

Hover or focus Ethernet details for **Copy**. On focus, use **Enter**, **Space** or **Ctrl+C**.

## ZeroTier

The ZeroTier mark shows when installed, even if stopped or disabled.
The switch never changes boot settings. Authorization may be required.
**Running** means status is unavailable. Check CLI or [NixOS status access](nix.md#nixos).

With CLI access, **Join network** accepts a 16-digit hexadecimal network ID.
Membership may require approval.

Select a connected network to check authorization and copy **My virtual IP**.
Expand **Network and device IDs** for both identifiers. **Other members** lists
[authorized devices](zerotier-directory.md) except yours, including offline devices.
[Rows](zerotier-names.md) show name, presence and address. Select a device for its ID.

Otherwise **Observed addresses** shows cached IPs, possibly stale.
Hover or focus **Virtual IP** to reveal **Copy**. Escape goes back.

## Tray

Scroll menus or use arrows. Left-click opens the menu of apps without another action.

Drag indicators to reorder. Manage hidden items through the clock menu. Click the crossed microphone to unmute the default input.

Popovers, menus, Sharing and ZeroTier animate height changes unless dock motion is off.
