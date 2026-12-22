# Files

Browse, share and manage files.

## Launch and picker

Open with **Mod+E**, the dock or `files [path]`. Pickers recheck selections; Save accepts paste.

Stilra opens folders here by default.

## Selection and views

**Ctrl+1** Details, **Ctrl+2** Grid. [Selection](../contracts/files.md#existing-behavior) supports Ctrl-click, Shift and dragging; footer totals selected sizes. In Details, drop on non-Name columns, headers or empty pathbar for this folder. Right-click headers/pathbar for actions. **Ctrl+H** toggles hidden files; **Ctrl+scroll** zooms.

## Navigation and devices

Breadcrumbs start at Home or the drive. Use **Ctrl+L** (path), **Alt+Up** (parent), **Ctrl+D** (bookmark).

## Network shares

Under **Network**, use **Connect to server** (or `\\server\share`, `smb://server/share`, **Ctrl+L**). **F5** refreshes; **Esc** cancels.

**Saved** reconnects bookmarks; **This computer** opens local shares. Right-click a folder for **[Share on network](samba.md)**; the panel lists waiting devices (**Allow**/**Block**) and why sharing is off.

Requires GVfs SMB support ([troubleshooting](troubleshooting.md#network-folders-and-sign-in)).

## Moving and deleting

Shared cuts paste once and pastes keep queue order. **Shift** swaps **Move to Trash** with **Delete permanently** and **Extract** with **Extract and Trash Archive**. Permanent deletion (**Shift+Delete**) requires confirmation. Mount-containing folders stay protected. Files checks entries before confirmation, rejecting replacements during deletion and Trash cleanup. **Restore** preserves filename bytes without overwriting. Drop on sidebar **Trash** to trash items or confirm deletion inside Trash. Permission errors may prompt Polkit.

A move to another disk verifies the originals before deleting them; if something changed or cleanup is unsafe, they are restored or you are told where to recover them; if claiming a file fails, both copies are kept. Closing Files cancels operations.

## Opening files

Enter opens selections. Executables, AppImages and copied launchers ask before running. For local executables, **Run in terminal** leaves a prompt open after exit. Custom file menus use `run-in-terminal`. **Open With** chooses apps or defaults, including the [image viewer](apps.md#image-viewer). In Properties (**Alt+Enter**), hover or focus read-only values for **Copy**.

## Archives

**Compress** asks for name and **Format**. ZIP passwords encrypt contents (AES-256), leaving names and metadata visible. Free space before retrying failed extractions. Canceled jobs stay canceled.

## Previews

Video thumbnails retry after two quiet seconds. Grid, Details and Properties show AppImage, `.exe`, `.dll` and Linux program icons without running programs. Type names **AppImage**, **Desktop app**, **Executable**.

URI commands accept schemes like `mailto:`; file commands get local paths.

A local Linux program takes its icon from its launcher, a sibling file (`tool.png` for `tool`), its own artwork or the generic executable icon.

See [contracts](../contracts/files.md) and [configuration](configuration.md#defaults).
