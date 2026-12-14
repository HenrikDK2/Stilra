# Files

## Launch and picker

Open Files with **Mod+E**, the dock or `files [path]`. File pickers use the same
browsing interface.

Save pickers support text selection and clipboard editing in the filename field.
Closing or accepting a picker makes its result final. A failed folder visit keeps
the displayed folder's metadata refresh active.

## Selection and views

**Ctrl+1** selects Details; **Ctrl+2** selects Grid. Ctrl-click toggles selection,
Shift extends it, and dragging empty space selects items. **Ctrl+H** shows hidden
files; **Ctrl+scroll** changes zoom.

## Navigation and devices

Use breadcrumbs or **Ctrl+L** to enter a path; **Alt+Up** opens the parent folder.
The sidebar lists places, bookmarks and devices. **Ctrl+D** bookmarks the current folder.

## Moving and deleting

Menus and shortcuts copy, move, rename and trash files. Dragging within a volume
moves; across volumes it copies. Ctrl forces copying; Shift forces moving.
Permanent deletion asks for confirmation; permission errors may offer administrator authentication.

Cross-filesystem moves claim originals into private recovery storage and verify
them before deletion. If an entry changes or cleanup cannot finish safely,
Files restores it or reports where recovery data remains. Backends unable to
claim an entry retain both copies and report failure. Closing cancels operations.

## Opening files

Enter opens the selection in its associated app. **Open With** chooses another
app or changes the default. Supported images can open in the built-in viewer.

## Archives

Context menus compress and extract archives. Encrypted ZIP creation protects
contents, leaving names and metadata visible; opening these archives requires
an AES-capable reader.

A space-limit abort stops that extraction. Retry can start another attempt after
the problem is resolved; cancelling the operation remains final.

## Previews

Supported images and videos get thumbnails. AppImage and Windows artwork previews
do not run programs; unsupported files retain type icons.

See [behavior contracts](../contracts/files.md) for developer-facing invariants.

The `files` block in [configuration](configuration.md#defaults) controls views,
sorting, thumbnails, archives, visible devices and custom actions.
