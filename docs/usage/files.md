# Files

## Launch and picker

Use **Mod+E**, dock or `files [path]`. Pickers revalidate selections. Save supports paste. Page through filters with arrows or wheel.

## Selection and views

**Ctrl+1** Details, **Ctrl+2** Grid. [Selection](../contracts/files.md#existing-behavior) supports Ctrl-click, Shift and dragging; the footer totals selected sizes. In Details, drop on non-Name columns, headers or empty pathbar for this folder. Right-click headers/pathbar for actions. **Ctrl+H** toggles hidden files; **Ctrl+scroll** zooms.

## Navigation and devices

Breadcrumbs start at Home or the drive. Use **Ctrl+L** (path), **Alt+Up** (parent), **Ctrl+D** (bookmark).

## Network shares

Under **Network**, choose **Connect to server** (or `\\server\share`, `smb://server/share`, **Ctrl+L**). **F5** refreshes; **Esc** cancels.

**Saved** reconnects bookmarks; **This computer** opens local shares. Right-click a folder for **[Share on network](samba.md)**; the panel lists waiting devices (**Allow**/**Block**) and why sharing is off.

Requires GVfs with SMB support ([troubleshooting](troubleshooting.md#network-folders-and-sign-in)).

## Moving and deleting

Shared cuts paste once. Paste keeps queue order. **Shift** swaps **Move to Trash** with **Delete permanently** and **Extract** with **Extract and Trash Archive**. Permanent deletion (**Shift+Delete**) requires confirmation. Mount-containing folders stay protected. Files checks entries before confirmation, rejecting replacements during deletion and Trash cleanup. **Restore** preserves filename bytes without overwriting. Drop on sidebar **Trash** to trash items or confirm deletion inside Trash. Permission errors may prompt Polkit.

Cross-filesystem moves verify originals in private storage before deletion. Changes or unsafe cleanup restore originals or report recovery locations. Failed claims preserve both copies. Closing cancels operations.

## Opening files

Enter opens selections. Executables, AppImages and copied launchers ask before running. For local executables, **Run in terminal** leaves a prompt open after exit. Custom file menus use `run-in-terminal`. **Open With** chooses apps or defaults, including the [image viewer](apps.md#image-viewer). Closing the viewer frees prefetched images.
In Properties (**Alt+Enter**), hover or focus read-only values to reveal **Copy**.
[Window tint](display.md#appearance) updates open Properties windows live.

## Archives

**Compress** asks for name and **Format**. Large bsdtar selections use private lists. ZIP passwords encrypt contents (AES-256), leaving names and metadata visible. Free space before retrying extraction. Cancellation stays final.

## Previews

Video thumbnails retry after two quiet seconds. Grid, Details and Properties show AppImage, `.exe`, `.dll` and Linux program icons without running programs. Type names **AppImage**, **Desktop app**, **Executable**.

MIME associations honor character classes and per-type resets. URI commands accept schemes like `mailto:`. File commands receive local paths.

Local Linux programs use matching launchers, sibling icons (`tool.png` for `tool`), title-associated ELF artwork or executable icons.

See [contracts](../contracts/files.md) and [configuration](configuration.md#defaults).
