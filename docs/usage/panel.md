# Panel

The left panel contains pinned apps, running windows, a calendar and system controls.

## Dock

Click an app to launch it or switch windows. Use its context menu or drag items
to pin, unpin and reorder them. The `panel` block in [configuration](configuration.md)
controls dock entries, clock format and appearance.

## Window previews

Hover a running app for live previews. Select one to focus or restore its window
on any workspace. Scrolling updates the hovered card. Keyboard navigation keeps
the selection visible. Launch indicators show apps starting.

## System controls

**Mod+S** opens networking, Bluetooth, audio, brightness, notifications and media
controls. Availability depends on host services and devices.
**Mod+N** opens the calendar. Escape closes popovers; click the clock or status
indicator to reopen them.

Scroll notification history with a wheel or touchpad. **Clear all** stays
in place while the list moves. Keyboard navigation brings the focused action
or reply into view.

Brightness scrolling advances even on hardware with only a few brightness levels;
the slider still selects an absolute percentage. Media controls preserve newer
track and position updates while a full player refresh is pending.

Hover or focus Ethernet details to reveal **Copy**. Press **Enter**, **Space** or **Ctrl+C** on a focused value.

## ZeroTier

Select the ZeroTier mark when enabled or running. The switch controls the
service without changing boot settings. Authorization may be required.
**Running** means status is unavailable. Check CLI or [NixOS status access](nix.md#nixos).

With CLI access, **Join network** accepts a 16-digit hexadecimal network ID.
Membership may require approval.

Select a connected network to check authorization and copy **My virtual IP**.
Expand **Network and device IDs** for both identifiers. **Other members** lists
[authorized devices](zerotier-directory.md) except yours, including offline devices.
Check the snapshot age. Select a device for its ID and addresses.

Without a directory, **Observed addresses** shows cached IPs, possibly stale.
Hover or focus **Virtual IP** to reveal **Copy**. Escape goes back.

## Tray

Compatible application indicators appear in the tray. Drag to reorder them; manage
hidden items through the clock menu. A crossed microphone means the default
microphone is muted; click to unmute.
