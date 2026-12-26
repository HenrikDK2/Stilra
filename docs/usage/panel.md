# Panel

Dock and panel share [live blur](display.md#appearance). Cards use `popover` unless you set `glass`.

## Monitors

All [monitors](monitors.md) show panels unless `outputs` selects `primary` or connectors like `DP-1`.

## Dock

Click to launch or switch. Right-click or drag to pin, unpin or reorder with writable configuration.
[Configure](configuration.md) dock entries, clock format and appearance in `panel`.

Icons bounce once, then every 800 ms until launch or 10 seconds.

## Window previews

Hover for previews. Select to focus or restore.
Scrolling updates hover. Keyboard navigation reveals selected cards.

## System controls

**Mod+S** opens controls on the focused panel. The clock includes suspend time.
**Mod+N** opens the calendar. Dates persist across months.
Escape closes popovers. Click the clock or indicator to reopen.

Set [app volume](panel-sound.md) before playback. Shift+Tab returns from the first row to tabs.

Wi-Fi lists compatible profiles per adapter. Manual VPN choices end startup reconnect. Bluetooth retains the scanning adapter during discovery.

Scroll notifications or saved sharing permissions. **Clear all** stays visible in history. Keyboard navigation reveals actions and replies.

Panel and keyboard share the first usable backlight by name. Panel brightness shows readback, overlay brightness shows requests. Brightness and microphone steps accumulate. Seeks accumulate until feedback or two idle seconds.

Hover Ethernet for **Copy** or focus and press **Enter**, **Space** or **Ctrl+C**.

## ZeroTier

Installed ZeroTier stays visible when stopped or disabled.
The switch preserves boot settings. Authorization may be required.
**Running** means status is unavailable. Check CLI or [NixOS status access](nix.md#nixos).

**Join network** needs CLI access and 16 hexadecimal digits. Approval may follow.

Connected networks show authorization, **My virtual IP** and IDs. **Other members** includes offline [authorized devices](zerotier-directory.md), excluding yours.
[Rows](zerotier-names.md) show name, presence and address. Select a device for its ID.

**Observed addresses** may show stale cached IPs.
Hover or focus **Virtual IP** for **Copy**. Escape returns.

## Tray

Scroll or use arrows. Enter, Space and left-click activate items or open menus. Bursts share one refresh.

Drag to reorder. Manage hidden indicators via clock menu. Click crossed microphone to unmute.

Dock motion controls popover and menu resizing.
