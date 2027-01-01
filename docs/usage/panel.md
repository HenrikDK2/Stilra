# Panel

Dock and panel share [live blur](display.md#appearance). Cards use `popover` or optional `glass`.

## Monitors

All [monitors](monitors.md) show panels unless `outputs` in `panel` selects `primary` or connectors like `DP-1`.

## Dock

Click to launch or switch. Drag to pin or reorder. Right-click an app and choose **Pin to rail** or **Unpin**. Changes require writable configuration.
[Configure](configuration.md) entries, clock and appearance in `panel`.

Icons bounce once, then every 800 ms until launch or 10 seconds.
Pinning makes programs executable. Gone files dim.
If watching files fails, pins update late.

## Window previews

Previews include app aliases in window opening order. Hover for previews. Select to focus or restore. Scrolling updates hover. Keyboard selections stay visible.
Indicators show apps starting.

## System controls

**Mod+S** opens controls on the focused panel. Clocks include suspend time.
**Mod+N** opens the calendar. Clock updates preserve the selected date, even at month or year rollover. Previous, Next and Today clear the selection.
Escape closes popovers. Click the clock or indicator to reopen.

Set [app volume](panel-sound.md) before playback. Shift+Tab returns from the first row to tabs.

Wi-Fi lists compatible profiles per adapter. Manual VPN choices end startup reconnect. Bluetooth retains its scanning adapter.

Scroll notifications or saved sharing permissions. **Clear all** stays visible. Keyboard focus reveals actions and replies.

Panel and keyboard share the first usable backlight by name. Panel brightness shows readback, overlay brightness shows requests. Brightness and microphone steps accumulate even on coarse devices. Keyboard seeks accumulate until playback feedback or two idle seconds.

Hover or focus Ethernet for **Copy**. Press **Enter**, **Space** or **Ctrl+C**.

## ZeroTier

ZeroTier stays visible when stopped or disabled. Switching preserves boot settings.
**Running** means status unavailable. Check CLI or [NixOS](nix.md#nixos).

**Join network** needs CLI access, 16 hex digits and sometimes approval.

Check authorization and copy **My virtual IP**.
Expand **Network and device IDs**. Directory lookups use lowercase network IDs. **Other members** includes offline [authorized devices](zerotier-directory.md), excluding yours.
[Rows](zerotier-names.md) show name, presence and address. Select for ID.

**Observed addresses** may be stale. Hover or focus **Virtual IP** for **Copy**. Escape returns.

## Tray

Scroll or use arrows. Enter/Space activates items. Left-click opens the menu of apps without another action. Bursts share one refresh. The tray requests new items in watcher order.

Drag to reorder. Clock menus manage hidden indicators. Click the crossed microphone to unmute the default input.

Popovers and menus animate height changes unless dock motion is off.
