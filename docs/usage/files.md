# Files

## Launch and picker

Use **Mod+E**, dock or `files [path]`. Pickers share browsing. Save supports paste.

## Selection and views

**Ctrl+1** Details, **Ctrl+2** Grid. [Selection](../contracts/files.md#existing-behavior) supports Ctrl-click, Shift and dragging; the footer totals selected sizes. In Details, drop on non-Name columns, headers, or empty pathbar for the current folder (right-click headers/pathbar for its menu). **Ctrl+H** toggles hidden files; **Ctrl+scroll** zooms.

## Navigation and devices

Breadcrumbs start at Home inside home, else the drive. Use **Ctrl+L** (path), **Alt+Up** (parent), **Ctrl+D** (bookmark).

## Network shares

Under **Network**, choose **Connect to server** (or `\\server\share`, `smb://server/share`, **Ctrl+L**). **F5** refreshes; **Esc** cancels.

**Saved** reconnects bookmarks; **This computer** opens local shares. Right-click a folder for **[Share on network](samba.md)**; the panel lists waiting devices (**Allow**/**Block**) and why sharing is off.

Requires GVfs with SMB support ([troubleshooting](troubleshooting.md#network-folders-and-sign-in)).

## Moving and deleting

Shared cuts paste once. Paste keeps its queue position. Holding **Shift** swaps **Move to Trash** → **Delete permanently** and **Extract** → **Extract and Trash Archive** live. Permanent deletion (**Shift+Delete**) asks first; folders with mounts are protected. Files checks each entry before confirmation and refuses replacements during deletion or Trash cleanup. In Trash, **Restore** preserves filename bytes and never overwrites; dropping on sidebar **Trash** moves there (or asks to delete if already in Trash). Permission errors may prompt Polkit.

Cross-filesystem moves verify originals in private recovery storage before deletion. Changes or unsafe cleanup restore originals or report recovery locations. If claiming fails, both copies remain. Closing cancels operations.

## Opening files

Enter opens selections. Executables, AppImages and copied launchers ask before running. For local executables, **Run in terminal** leaves a prompt open after exit. Custom file menus use `run-in-terminal`. **Open With** chooses apps or defaults, including the [image viewer](apps.md#image-viewer). Closing the viewer frees prefetched images.
In Properties (**Alt+Enter**), hover or focus read-only values to reveal **Copy**.
[Window tint](display.md#appearance) updates open Properties windows live.

## Archives

Choose **Compress**, enter a name and select **Format**. ZIP passwords encrypt contents (AES-256). Names and metadata remain visible. Resolve space limits before retrying extraction. Cancellation stays final.

## Previews

Images and videos get thumbnails. Grid, Details and Properties show AppImage, `.exe`, `.dll` and Linux program icons without running programs. Type names **AppImage**, **Desktop app**, **Executable**.

File associations honor character classes and per-type resets in the shared MIME database. URI commands accept schemes such as `mailto:`. File-only commands receive local paths.

For local Linux programs, Files checks matching launchers, sibling icons like `tool.png` for `tool`, and title-associated PNGs in ELF files. Programs without artwork show an executable icon.

See [contracts](../contracts/files.md) and [configuration](configuration.md#defaults).
