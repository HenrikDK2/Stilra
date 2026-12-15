# Files

## Launch and picker

Launch with **Mod+E**, dock or `files [path]`. Pickers share browsing. Save supports clipboard editing.

## Selection and views

**Ctrl+1** selects Details, **Ctrl+2** Grid. [Selection](../contracts/files.md#existing-behavior) supports Ctrl-click, Shift and dragging. **Ctrl+H** shows hidden files. **Ctrl+scroll** zooms.

## Navigation and devices

Breadcrumbs start at Home inside your home folder, otherwise at the drive. Root shows only the drive. Use **Ctrl+L** (path) or **Alt+Up** (parent).

Headings toggle groups. **Home**/**End** reach the first/last row. **Ctrl+D** bookmarks this folder.

## Network shares

Choose **Connect to SMB…** under **Network**. Enter a hostname or IP to browse, or connect directly with `\\server\share` or `smb://server/share`. **Ctrl+L** accepts SMB URLs. Sign in when prompted. **Cancel** preserves your folder.

**Browse Network** discovers servers for 30 seconds. **Refresh** restarts discovery. **Saved** reconnects bookmarks. **This computer** opens local shares. Right-click a folder you own to [share it](samba.md).

Requires GVfs with SMB support. See [troubleshooting](troubleshooting.md#network-folders-and-sign-in).

## Moving and deleting

**Paste into** appears when available. In default menus, **Shift+right-click** replaces **Move to Trash** with **Delete permanently**. Permanent deletion requires confirmation, including **Shift+Delete**. Permission errors may offer Polkit authentication.

Cross-filesystem moves claim and verify originals in private recovery storage before deletion. Changes or unsafe cleanup restore originals or report recovery locations. If claiming fails, both copies remain and failure is reported. Closing cancels operations.

## Opening files

Enter opens selections. For local executables, **Run in terminal** leaves a prompt open after exit. Custom file menus use `run-in-terminal`. **Open With** chooses apps or defaults, including the [image viewer](apps.md#image-viewer).
In Properties (**Alt+Enter**), hover or focus read-only values to reveal **Copy**.
[Wallpaper tint](display.md#appearance) updates open Properties windows live.

## Archives

Choose **Compress**, enter a name and select **Format**. ZIP passwords encrypt contents (AES-256). Names and metadata remain visible. Resolve space limits before retrying extraction. Cancellation stays final.

## Previews

Images and videos get thumbnails. Grid, Details and Properties show AppImage, `.exe`, `.dll` and Linux program icons without running programs.

For local Linux programs, Files checks matching launchers, sibling icons like `tool.png` for `tool`, and title-associated PNGs in ELF files. Recognized programs without artwork show an executable icon.

See [contracts](../contracts/files.md) and [configuration](configuration.md#defaults).
