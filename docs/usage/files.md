# Files

## Launch and picker

Launch with **Mod+E**, dock or `files [path]`. Pickers share browsing. Save supports clipboard editing. Accept or close to finish. Metadata refresh survives navigation failures.

## Selection and views

**Ctrl+1** selects Details and **Ctrl+2** Grid. Ctrl-click toggles selection. Shift extends it. Drag empty space to select. **Ctrl+H** shows hidden files. **Ctrl+scroll** zooms.

## Navigation and devices

Navigate with breadcrumbs, **Ctrl+L** (path) or **Alt+Up** (parent). Toggle **Places**, **Network**, **Bookmarks** and **Devices** by heading. **Home**/**End** reach the first/last row. **Ctrl+D** bookmarks the current folder.

## Network shares

**This computer** opens accessible local Samba folders directly. **Saved** reconnects GTK bookmarks through GVfs. Edit local bookmarks under **Bookmarks**. Hosts distinguish duplicate mounts. A check marks the current share. The footer shows capacity.

Choose **Browse Network** (**Browse** when narrow), then a server and share. **Enter address** accepts an IPv4 address. Use `smb://server/share` there or with **Ctrl+L**. Sign in when prompted. **Cancel** preserves your folder.

Use Tab, arrows and Enter. Discovery refreshes for 30 seconds, preserving edits, selection and scroll. **Refresh** restarts discovery. Errors offer **Retry**.

Requires GVfs with SMB support. Discovery uses WSD and mDNS. See [troubleshooting](troubleshooting.md#network-folders-and-sign-in).

## Moving and deleting

Menus and shortcuts copy, move, rename and trash. Dragging within a volume moves; across volumes copies. Ctrl forces copying; Shift moving. Permanent deletion requires confirmation; permission errors may offer Polkit administrator authentication.

Cross-filesystem moves claim and verify originals in private recovery storage before deletion. Changes or unsafe cleanup restore originals or report recovery locations. If claiming fails, both copies remain and failure is reported. Closing cancels operations.

## Opening files

Enter opens selections. **Open With** chooses apps or defaults, including the image viewer.
In Properties (**Alt+Enter**), hover or focus read-only values to reveal **Copy**.

## Archives

Choose **Compress**, enter a name and select **Format**. ZIP passwords encrypt contents (AES-256). Names and metadata remain visible. Resolve space limits before retrying extraction. Cancellation stays final.

## Previews

Images and videos get thumbnails. Grid, Details and Properties show embedded AppImage, `.exe` and `.dll` icons without running programs. Missing or unsupported artwork falls back to type icons.

See [contracts](../contracts/files.md) and [configuration](configuration.md#defaults).
