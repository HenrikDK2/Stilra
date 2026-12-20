# Panel

The left panel shows pinned apps, running windows, a calendar and system controls.
The dock shares the panel’s [live blur](display.md#appearance). Panel cards use
`popover` unless you set `glass`.

## Dock

Click apps to launch or switch windows. Right-click or drag to pin, unpin
and reorder them. [Configure](configuration.md) dock entries, clock format
and appearance in `panel`.

## Window previews

Hover running apps for live previews. Select one to focus or restore its window
on any workspace. Scrolling updates the hovered card. Keyboard navigation keeps
selections visible. Indicators show apps starting.

## System controls

**Mod+S** opens networking, Bluetooth, audio, brightness, notifications and media
controls. Availability depends on host services and devices.
Each Wi-Fi row uses only the saved profiles available on its own adapter. A manual VPN choice ends the startup reconnect attempt for this session.
Bluetooth keeps the scanning adapter selected until discovery stops.
**Mod+N** opens the calendar. Escape closes popovers; click the clock or status
indicator to reopen them.

Scroll notification history with a wheel or touchpad. **Clear all** stays
in place while the list moves. Keyboard navigation brings the focused action
or reply into view.

The panel and keyboard choose the first usable backlight by name. The panel shows the observed level and the keyboard overlay shows the requested level.
Rapid brightness and microphone wheel steps build on pending requests. Brightness advances even on coarse displays and the slider selects an absolute percentage. Media controls preserve newer
track and position updates even after repeated refreshes. Keyboard seeks accumulate until playback feedback arrives.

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

A full refresh includes a single live reading and indexes directory names by device ID.

Otherwise **Observed addresses** shows cached IPs, possibly stale.
Hover or focus **Virtual IP** to reveal **Copy**. Escape goes back.

## Tray

Long menus fit the output. Scroll over a page or navigate with the keyboard to reach the remaining rows. A left click on a menu-only indicator asks the application to show its own menu when it provides no menu model.

The panel combines bursts of registration changes into one follow-up tray refresh.

Compatible application indicators appear in the tray. Drag to reorder them; manage
hidden items through the clock menu. A crossed microphone means the default
microphone is muted; click to unmute.

Popovers, menus and the Sharing and ZeroTier pages animate their height when their content changes, unless dock motion is off.
