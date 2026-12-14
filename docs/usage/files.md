# Files

## Launch and picker

Open Files with **Mod+E**, the dock or `files [path]`. File pickers use the same
browsing interface.

## Selection and views

**Ctrl+1** selects Details; **Ctrl+2** selects Grid. Ctrl-click toggles selection,
Shift extends it, and dragging empty space selects items. **Ctrl+H** shows hidden
files; **Ctrl+scroll** changes zoom.

## Navigation and devices

Use breadcrumbs or **Ctrl+L** to enter a path; **Alt+Up** opens the parent folder.
The sidebar lists places, bookmarks and devices. **Ctrl+D** bookmarks the current folder.

## Network shares

Select **Network** in the sidebar to discover SMB servers on connected networks,
including LAN and ZeroTier. Open a server, choose a share and sign in when prompted.
The mounted folder opens in Files with the usual file operations. Mounted shares
also appear under **Devices** with readable names.

Use **Refresh** to discover newly available servers. If discovery is unavailable,
enter `smb://server/share` in the Network address field or with **Ctrl+L**. Enter
credentials in the sign-in form, never in the address. **Cancel** returns to the
previous folder without applying a late connection result.

GVfs and its SMB backend must be installed. Automatic discovery needs WSD or mDNS
advertisements and permitted multicast traffic; network membership alone does
not publish a share. The server controls access and must enable file sharing.

## Moving and deleting

Menus and shortcuts copy, move, rename and trash files. Dragging within a volume
moves; across volumes it copies. Ctrl forces copying; Shift forces moving.
Permanent deletion asks for confirmation; permission errors may offer administrator authentication.

## Opening files

Enter opens the selection in its associated app. **Open With** chooses another
app or changes the default. Supported images can open in the built-in viewer.

## Archives

Context menus compress and extract archives. Encrypted ZIP creation protects
contents, leaving names and metadata visible; opening these archives requires
an AES-capable reader.

## Previews

Supported images and videos get thumbnails. AppImage and Windows artwork previews
do not run programs; unsupported files retain type icons.

See [behavior contracts](../contracts/files.md) for developer-facing invariants.

The `files` block in [configuration](configuration.md#defaults) controls views,
sorting, thumbnails, archives, visible devices and custom actions.
