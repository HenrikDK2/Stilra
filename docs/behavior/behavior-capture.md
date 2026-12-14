# Seek and capture

## Seek

Press **Mod+Space** to search apps, files and folders. Enter opens the selected result; Ctrl+Enter opens its containing folder. Seek also evaluates simple arithmetic and copies the result.

## Screenshots

**Print** opens the screenshot editor. Select a window, region or display, then annotate, blur or crop it. **Ctrl+C** copies, **Ctrl+S** saves and **Escape** cancels. **Shift+Print** saves the full output under the pointer.

## Screen sharing

Sharing requires session D-Bus, PipeWire, WirePlumber and xdg-desktop-portal configured for Stilra. Select a display, window or region when an app asks to share.

The panel's **LIVE** indicator opens the active-share list. **Mod+Shift+P** toggles private mode; **Mod+Shift+X** stops every capture. You can also stop individual shares and revoke remembered permissions in the sharing controls.

## Global shortcuts

Apps can request shortcuts that work in the background. The permission dialog lets you choose keys or mouse buttons and approve background access. Desktop shortcuts and bare primary mouse buttons are reserved.

Use `stilra shortcuts` to list registered apps, then `stilra shortcuts manage APP` to edit or remove an app's bindings. The app must register its actions first. See the [CLI guide](../cli.md).

## Configuration

The `screenshare` block controls capture quality, notification hiding, remembered permissions and excluded windows. Start with `wm --default-config`; use [application rules](behavior-config.md#application-rules) for per-app permissions.
