# Files

## Launch and picker

**Mod+E**, Dock or `files [path]`. Pickers recheck selections. Save supports paste and asynchronous checks.

## Selection and views

**Ctrl+1** Details, **Ctrl+2** Grid. [Select](../contracts/files.md#existing-behavior) with Ctrl-click, Shift or drag. Footer totals selection. Details shows item and cached folder sizes immediately; visible folders measure concurrently. Dropping outside Name targets this folder. Right-click headers/pathbar for actions. **Ctrl+H** hidden files. **Ctrl+scroll** zoom. Type or **Ctrl+F** searches recursively by name, path, acronym or launcher metadata, ranked by frecency. Results show parents; **Esc** restores. Pickers filter locally. **Tab** completes paths.

## Navigation and devices

Breadcrumbs start at Home or drive. Shared-power drives unmount without powering off siblings. **Ctrl+L** path, **Alt+Up** parent, **Ctrl+D** bookmark.

## Network shares

**Network** → **Connect to server**, or enter `\\server\share` or `smb://server/share` with **Ctrl+L**. **F5** refreshes, **Esc** cancels.

**Saved** reconnects bookmarks. **This computer** opens local shares. Folder menus offer [encrypted sharing](samba.md), device controls (**Allow**/**Block**) and diagnostics.

Requires GVfs SMB support ([troubleshooting](troubleshooting.md#network-folders-and-sign-in)).

## Moving and deleting

Shared cuts paste once, in queue order. **Shift** changes **Move to Trash** to **Delete permanently** and **Extract** to **Extract and Trash Archive**. **Shift+Delete** requires confirmation. Mount-containing folders stay protected. Pre-confirmation checks reject replacements during deletion and Trash cleanup. **Restore** preserves filename bytes without overwriting. Dropping onto **Trash** trashes items or confirms deletion inside Trash. Polkit authenticates permission errors (`org.stilra.files.remove` / `stilra-files-remove`).

Cross-disk moves verify originals before deletion. Unsafe cleanup restores originals or gives recovery locations. Failed claims keep both copies. Closing cancels operations and waits for disk writers.

## Opening files

Enter opens selections. Executables, AppImages and copied launchers require confirmation; Run rechecks files; closing waits ≤5 s. Local **Run in terminal** keeps a prompt. Menus support `run-in-terminal`. Background commands use this folder. **Open With** chooses apps or defaults, including the [image viewer](apps.md#image-viewer). **Properties** (**Alt+Enter**) values copy on hover or focus.

## Archives

**Compress** asks name and format. Search-result archives use the current folder and relative member paths. Passwords require ZIP (AES-256). Names and metadata remain visible. Free space before retrying extraction. Canceled jobs stay canceled.

## Previews

Videos retry after two quiet seconds. Preview AppImage, `.exe`, `.dll` and Linux icons without execution. Content also names **AppImage**, **Desktop app**, **Executable**. Launcher previews retry alternate formats and theme directories within limits. Local Linux programs use launcher icons, sibling files (`tool.png` for `tool`), embedded artwork, then generic executable icons.

URI commands accept `mailto:`. File commands receive local paths.

See [contracts](../contracts/files.md) and [configuration](configuration.md#defaults).
