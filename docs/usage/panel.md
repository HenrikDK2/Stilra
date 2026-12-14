# Panel

The left panel contains pinned apps, running windows, a calendar and system controls.

## Dock

Click an app to launch it or switch windows. Use its context menu or drag items
to pin, unpin and reorder them. The `panel` block in [configuration](configuration.md)
controls dock entries, clock format and appearance.

## Window previews

Hover a running app for live previews. Select one to restore or focus its window,
including windows on other workspaces. Launch indicators show apps starting.

## System controls

**Mod+S** opens networking, Bluetooth, audio, brightness, notifications and media
controls. Availability depends on host services and devices.
**Mod+N** opens the calendar. Escape closes popovers; click the clock or status
indicator to reopen them.

Brightness scrolling advances even on hardware with only a few brightness levels;
the slider still selects an absolute percentage. Media controls preserve newer
track and position updates while a full player refresh is pending.

## Tray

Compatible application indicators appear in the tray. Drag to reorder them; manage
hidden items through the clock menu. A crossed microphone means the default
microphone is muted; click to unmute.
