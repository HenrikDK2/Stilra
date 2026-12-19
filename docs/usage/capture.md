# Search and capture

## Seek

**Mod+Space** searches apps, files and folders. Enter opens a result;
Ctrl+Enter opens its containing folder. Seek also evaluates simple arithmetic
and copies the result. Enter and Ctrl+Enter keep their requested action while
waiting for search results, even after the modifier is released.

Use the arrow keys to bring the selected result into view. Reduced motion
makes scrolling immediate. When results change order, Seek keeps the same
file selected if it still matches.

Seek searches visible home files and known Steam game folders. For a versioned
program such as `Tool.2.1.exe`, try `tool.exe`. Local Linux programs, AppImages
and Windows programs use the same icon lookup as Files. Search never runs
a program to obtain artwork.

## Screenshots

**Print** opens the editor. Select a window, region or display, then annotate,
blur or crop. **Ctrl+C** copies, **Ctrl+S** saves and **Escape** cancels,
including pending capture and export actions.
**Shift+Print** saves the full output under the pointer.

## Screen sharing

Sharing requires session D-Bus, PipeWire, WirePlumber and xdg-desktop-portal using
Stilra's backend. Choose a display, window or region when an app asks to share.
In a scrolling list, grab the scrollbar thumb to stop motion and drag from
its current position. Click the track to jump.

The panel's **LIVE** indicator opens active shares. **Mod+Shift+P** toggles private
mode; **Mod+Shift+X** stops every capture. Sharing controls also stop individual
shares and revoke remembered permissions.

Pausing or enabling private mode discards unfinished visible frames before the
paused or private view is delivered. Locking replaces captured content with black
in every share, screenshot and direct capture, 10-bit buffers included.
Revoking a saved permission also cancels a share still starting from that permission.

A PipeWire release whose shared-memory layout Stilra does not support fails the share with
a "Screen sharing failed" notification naming the release; update Stilra.

For direct capture requests, an **Allow once** answer covers the exact source
shown in that request. Windows or displays with matching labels need separate
answers. Listing windows, with either toplevel protocol, is a separate
permission; only the panel may close or move them.
Allowing a request to list windows or follow the pointer, for the session or
always, allows only that until the app disconnects; it never allows capturing
screens or windows. Only capture answers are remembered.

## Capture settings

The `screenshare` block in [configuration](configuration.md#defaults) controls
quality, notifications, remembered permissions and excluded windows (redacted across overlaps and Overview).
[Application rules](configuration.md#application-rules) grant per-app permissions.
Toasts hold while locked or sharing.
Apps can also request [global shortcuts](shortcuts.md#global-shortcuts) for background actions.

The private Wayland protocols (share, panel, launcher, test control) are generated once in `libs/protocol/protocols`.

Every ScreenCast failure path is logged at warn with a closed reason.
