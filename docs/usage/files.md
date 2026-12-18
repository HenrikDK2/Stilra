# Files

## Launch and picker

Use **Mod+E**, dock or `files [path]`. Pickers share browsing. Save supports paste.

## Selection and views

**Ctrl+1** selects Details, **Ctrl+2** Grid. [Selection](../contracts/files.md#existing-behavior) supports Ctrl-click, Shift and dragging. **Ctrl+H** shows hidden files. **Ctrl+scroll** zooms.

## Navigation and devices

Breadcrumbs start at Home within your home folder, otherwise at the drive. Root shows only the drive. Use **Ctrl+L** (path) or **Alt+Up** (parent).

**Ctrl+D** bookmarks this folder.

## Network shares

Under **Network**, choose **Connect to server**. Pick a server or enter its name or IP. Choose a folder and **Connect**, or enter `\\server\share` or `smb://server/share`. **Ctrl+L** accepts SMB URLs. **F5** refreshes discovery. **Esc** returns or cancels.

**Saved** reconnects bookmarks. **This computer** opens local shares. Right-click a folder and choose **[Share on network](samba.md)**; the panel lists every waiting device with **Allow** and **Block**, and says why sharing is off.

Requires GVfs with SMB support. See [troubleshooting](troubleshooting.md#network-folders-and-sign-in).

## Moving and deleting

Reopened menus reflect shortcut overrides. **Paste into** appears when available. In default menus, **Shift+right-click** replaces **Move to Trash** with **Delete permanently**, live while open. Permanent deletion, including **Shift+Delete**, asks first. Folders containing mounts are never trashed or deleted. Inside Trash, **Restore** moves items back without replacing anything; dropping files on the sidebar **Trash** moves them there, and dropping ones already in Trash asks to delete them. Permission errors may offer Polkit authentication.

Cross-filesystem moves verify originals in private recovery storage before deletion. Changes or unsafe cleanup restore originals or report recovery locations. If claiming fails, both copies remain. Closing cancels operations.

## Opening files

Enter opens selections. Executables, AppImages and copied launchers ask before running. For local executables, **Run in terminal** leaves a prompt open after exit. Custom file menus use `run-in-terminal`. **Open With** chooses apps or defaults, including the [image viewer](apps.md#image-viewer).
In Properties (**Alt+Enter**), hover or focus read-only values to reveal **Copy**.
[Window tint](display.md#appearance) updates open Properties windows live.

## Archives

Choose **Compress**, enter a name and select **Format**. ZIP passwords encrypt contents (AES-256). Names and metadata remain visible. Resolve space limits before retrying extraction. Cancellation stays final.

## Previews

Images and videos get thumbnails. Grid, Details and Properties show AppImage, `.exe`, `.dll` and Linux program icons without running programs. Type names **AppImage**, **Desktop app**, **Executable**.

For local Linux programs, Files checks matching launchers, sibling icons like `tool.png` for `tool`, and title-associated PNGs in ELF files. Programs without artwork show an executable icon.

See [contracts](../contracts/files.md) and [configuration](configuration.md#defaults).
