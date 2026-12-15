# Files

## Launch and picker

Launch with **Mod+E**, the dock or `files [path]`. Pickers share browsing; Save filenames support clipboard editing. Accepting or closing finalizes the result. Failed navigation preserves metadata refresh.

## Selection and views

**Ctrl+1** selects Details; **Ctrl+2** Grid. Ctrl-click toggles selection; Shift extends it; drag empty space to select. **Ctrl+H** shows hidden files; **Ctrl+scroll** zooms.

## Navigation and devices

Use breadcrumbs or **Ctrl+L** for paths; **Alt+Up** opens the parent. The sidebar lists places, bookmarks and devices; **Ctrl+D** bookmarks the current folder.

## Network shares

Select sidebar **Network** for SMB servers on LAN or ZeroTier. Click a server, then a share, to connect. The trail opens named destinations. Tab focuses it; arrows choose a destination and Enter opens it.

Discovery refreshes for 30 seconds, preserving your address, selection and scrolling. **Refresh** starts again. Enter `smb://server/share` in Network or **Ctrl+L** when a server is absent. Use the sign-in form for credentials. **Cancel** preserves the previous folder.

Errors show a notification and inline guidance with **Retry**. Mounted shares appear under **Devices**. GVfs and its SMB backend are required. Discovery needs WSD or mDNS advertisements and permitted multicast; ZeroTier membership alone does not publish shares. The server controls access.

## Moving and deleting

Menus and shortcuts copy, move, rename and trash. Dragging within a volume moves; across volumes copies. Ctrl forces copying; Shift moving. Permanent deletion requires confirmation; permission errors may offer Polkit administrator authentication.

Cross-filesystem moves claim and verify originals in private recovery storage before deletion. Changes or unsafe cleanup restore originals or report recovery locations. If claiming fails, both copies remain and failure is reported. Closing cancels operations.

## Opening files

Enter opens selections; **Open With** chooses apps or changes defaults. Supported images can open in the built-in viewer.

## Archives

Menus compress and extract archives. Encrypted ZIP protects contents while leaving names and metadata visible; readers must support AES. Space-limit aborts stop extraction; resolve the problem before retrying. Cancellation stays final.

## Previews

Images and videos get thumbnails. AppImage and Windows artwork previews never execute programs; unsupported files retain type icons.

See [behavior contracts](../contracts/files.md) and Files [configuration](configuration.md#defaults).
