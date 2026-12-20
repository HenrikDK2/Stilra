# Panel

The dock shares the panel’s [live blur](display.md#appearance). Panel cards use
`popover` unless you set `glass`.

## Dock

Click apps to launch or switch windows. Right-click or drag to pin, unpin
and reorder them. [Configure](configuration.md) dock entries, clock format
and appearance in `panel`.

While an app starts, its icon lifts 4 px and the tile pulses every 800 ms.
The first matching window ends the bounce and the tint fades away.
If no window opens, the animation stops after 10 seconds.

## Window previews

Hover running apps for live previews. Select one to focus or restore its window
on any workspace. Scrolling updates the hovered card. Keyboard navigation keeps
selections visible. Indicators show apps starting.

## System controls

**Mod+S** opens available system controls. The clock counts suspend time. **Mod+N** opens the calendar. Selected dates stay visible across month changes. Escape closes popovers. Click the clock or status indicator to reopen them.

Wi-Fi shows profiles compatible with each adapter. Manual VPN choices end startup reconnect. Bluetooth keeps the scanning adapter selected during discovery.

Scroll notification history by wheel or touchpad. **Clear all** stays visible. Keyboard navigation reveals focused actions and replies.

Panel and keyboard share the first usable backlight by name. The panel shows observed brightness, the overlay requested brightness. The slider sets absolute levels. Brightness and microphone steps accumulate even on coarse devices. Media refreshes preserve newer signals. Keyboard seeks accumulate until playback feedback arrives or two seconds pass without another seek.

Hover or focus Ethernet details to reveal **Copy**. Press **Enter**, **Space** or **Ctrl+C** on a focused value.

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

Scroll long menus or use arrow keys. Left-clicking a menu-only indicator falls back to its native menu. Registration bursts share one follow-up refresh.

Drag indicators to reorder. Manage hidden items through the clock menu. Click the crossed microphone to unmute the default input.

Popovers, menus and the Sharing and ZeroTier pages animate their height when their content changes, unless dock motion is off.
