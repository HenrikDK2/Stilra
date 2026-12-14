# Files

## Launch and picker

Launch with **Mod+E**, the dock or `files [path]`. Pickers share browsing; Save filenames support selection and clipboard editing. Accepting or closing finalizes the result. Failed navigation keeps the displayed folder's metadata refresh active.

## Selection and views

**Ctrl+1** selects Details; **Ctrl+2** Grid. Ctrl-click toggles selection; Shift extends it; dragging empty space selects items. **Ctrl+H** shows hidden files; **Ctrl+scroll** zooms.

## Navigation and devices

Use breadcrumbs or **Ctrl+L** for paths; **Alt+Up** opens the parent. The sidebar lists places, bookmarks and devices; **Ctrl+D** bookmarks the current folder.

## Network shares

Select sidebar **Network** to discover SMB servers, including on LAN or ZeroTier. Choose a server and share, then sign in. Mounted shares support usual operations and appear under **Devices**.

**Refresh** finds new servers. Enter `smb://server/share` in Network's address field or **Ctrl+L** when discovery fails. Credentials belong in the sign-in form, never addresses. **Cancel** returns to the previous folder and ignores late replies.

Install GVfs and its SMB backend. Discovery requires WSD or mDNS advertisements and permitted multicast. Network membership alone does not publish shares; the server must enable sharing and controls access.

## Moving and deleting

Menus and shortcuts copy, move, rename and trash files. Dragging within a volume moves; across volumes copies. Ctrl forces copying; Shift moving. Permanent deletion requires confirmation; permission errors may offer administrator authentication.

Cross-filesystem moves claim and verify originals in private recovery storage before deletion. Changes or unsafe cleanup restore originals or report recovery locations. If claiming fails, both copies remain and failure is reported. Closing cancels operations.

## Opening files

Enter opens selections in associated apps; **Open With** chooses apps or changes defaults. Supported images can open in the built-in viewer.

## Archives

Menus compress and extract archives. Encrypted ZIP protects contents while leaving names and metadata visible; readers must support AES. Space-limit aborts stop extraction; resolve the problem before retrying. Cancellation stays final.

## Previews

Supported images and videos get thumbnails. AppImage and Windows artwork previews never execute programs; unsupported files retain type icons.

See [behavior contracts](../contracts/files.md). The `files` [configuration](configuration.md#defaults) controls views, sorting, thumbnails, archives, devices and custom actions.
