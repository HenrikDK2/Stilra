# Search and capture

## Seek

**Mod+Space** searches apps, files and folders. Enter opens a result;
Ctrl+Enter opens its containing folder. Seek also evaluates simple arithmetic
and copies the result. Enter and Ctrl+Enter keep their action while waiting
for results, even after the modifier is released.

Seek waits for missing selections to return, canceling pending opens only if still missing when scanning ends.

Seek searches visible home files and Steam folders, folding accents and matching path segments, acronyms, and `GenericName`/`Keywords`. Remembered visible paths appear outside both roots. Files searches below the current folder.

For `Tool.2.1.exe`, try `tool.exe`. Linux programs, AppImages and
Windows programs share Files' icon lookup; search never runs programs for artwork.

## Screenshots

**Print** opens the editor to select a window, region or display, then
annotate, blur or crop. **Ctrl+C** copies, **Ctrl+S** saves and **Escape**
cancels capture and background export before publication. **Shift+Print** saves
the full output under the pointer. An unavailable named output stops capture. Tab reaches colors and widths. Escape cancels a restarted crop before leaving the editor.
Switching tools mid-crop or canceling a mode change preserves annotations and undo/redo history.
Delays allow pointer input through. Window crops stay inside the captured window.

## Screen sharing

Sharing needs session D-Bus, PipeWire, WirePlumber and xdg-desktop-portal with Stilra’s backend. Choose a display, window or region. Dialogs follow your theme, and apps are told when scheme or accent change.

The panel's **LIVE** indicator opens active shares. **Mod+Shift+P** toggles
private mode; **Mod+Shift+X** stops all captures. Sharing controls also stop
individual shares and revoke saved permissions.

Cursor metadata reserves 256×256 pixels, and `PickColor` keeps fractional coordinates.

Pausing or enabling private mode discards unfinished frames before delivering
the paused or private view. Locking blacks out every share, screenshot and
direct capture, including 10-bit buffers. Revoking a saved permission cancels
shares still starting from it.

An unsupported PipeWire shared-memory layout fails with a "Screen sharing
failed" notification naming the release; update Stilra.

For direct capture, **Allow once** applies per source, even with identical labels. Listing windows and tracking pointers require separate permissions that expire on disconnect and never permit capture. Only the panel can move or close windows. Only capture decisions persist.

## Capture settings

The `screenshare` block in [configuration](configuration.md#defaults) sets
quality, notifications, remembered permissions and excluded windows (redacted
across overlaps and Overview). [Application rules](configuration.md#application-rules)
grant per-app permissions. Toasts hold while locked or sharing. Apps can
request [global shortcuts](shortcuts.md#global-shortcuts) for background actions.
