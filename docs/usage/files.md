# Files

## Launch and picker

Use **Mod+E**, Dock or `files [path]`. Pickers recheck selections. Save accepts paste and checks destinations in the background.

## Selection and views

**Ctrl+1** Details, **Ctrl+2** Grid. [Select](../contracts/files.md#existing-behavior) with Ctrl-click, Shift or dragging. Footer totals selection. In Details, drop outside Name, on headers or empty pathbar for this folder. Right-click headers/pathbar for actions. **Ctrl+H** toggles hidden files. **Ctrl+scroll** zooms. Type to filter.

## Navigation and devices

Breadcrumbs start at Home or drive. **Ctrl+L** path, **Alt+Up** parent, **Ctrl+D** bookmark.

## Network shares

**Network** → **Connect to server**, or enter `\\server\share` or `smb://server/share` with **Ctrl+L**. **F5** refreshes, **Esc** cancels.

**Saved** reconnects bookmarks. **This computer** opens local shares. Right-click a folder to [share it](samba.md), review waiting devices (**Allow**/**Block**) or see why sharing is off.

Requires GVfs SMB support ([troubleshooting](troubleshooting.md#network-folders-and-sign-in)).

## Moving and deleting

Shared cuts paste once, in queue order. **Shift** changes **Move to Trash** to **Delete permanently** and **Extract** to **Extract and Trash Archive**. **Shift+Delete** requires confirmation. Mount-containing folders stay protected. Files checks entries before confirmation and rejects replacements during deletion and Trash cleanup. **Restore** preserves filename bytes without overwriting. Drop on sidebar **Trash** to trash items or confirm deletion inside Trash. Permission errors may prompt Polkit.

Cross-disk moves verify originals before deletion. Unsafe cleanup restores originals or gives recovery locations. Failed claims keep both copies. Closing cancels operations and waits for disk writers.

## Opening files

Enter opens selections. Executables, AppImages and copied launchers require confirmation. Local **Run in terminal** keeps a prompt. Menus support `run-in-terminal`. Background commands run in the current folder. **Open With** chooses apps or defaults, including the [image viewer](apps.md#image-viewer). In **Properties** (**Alt+Enter**), hover or focus values to copy.

## Archives

**Compress** asks for name and format. Passwords require ZIP (AES-256). Names and metadata remain visible. Free space before retrying failed extractions.

## Previews

Videos retry after two quiet seconds. Preview AppImage, `.exe`, `.dll` and Linux icons without execution. URI commands accept schemes like `mailto:`. File commands receive local paths.

See [contracts](../contracts/files.md) and [configuration](configuration.md#defaults).
