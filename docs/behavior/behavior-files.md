# Files

## Launch and picker

Open Files with **Mod+E**, the dock or `files [path]`. Apps use the same browsing interface when asking you to open or save a file.

## Selection and view geometry

Switch between Details and Grid with **Ctrl+1** and **Ctrl+2**. Ctrl-click toggles a selection; Shift extends it. Drag empty space to select several items. **Ctrl+H** shows hidden files, and **Ctrl+scroll** changes zoom.

## Navigation and devices

Use breadcrumbs or **Ctrl+L** to enter a path. **Alt+Up** opens the parent folder. Places, bookmarks and available devices appear in the sidebar; **Ctrl+D** bookmarks the current folder.

## Trash and drag operations

Copy, move, rename and trash files through the context menu or keyboard shortcuts. Dragging within a volume moves; dragging across volumes copies. Ctrl forces a copy and Shift forces a move. Permanent deletion asks for confirmation; permission errors may offer an administrator prompt.

## Application launching and menus

Enter opens the selection using its associated application. **Open With** chooses another app or changes the default. Supported images can open in the built-in viewer. Context menus also offer archive extraction and compression.

## Files archive and device settings

The `files` block controls archive preferences and visible devices. Encrypted ZIP creation protects file contents; names and metadata remain visible. An AES-capable reader is required to open those archives.

## Program icons

Files shows application icons and supported image or video thumbnails. AppImage and Windows program artwork can be previewed without running the program. Unsupported files keep their type icon.

View, sort, thumbnail and custom-action settings live in the [shared config](behavior-config.md). Use `wm --default-config` as the starting point.
