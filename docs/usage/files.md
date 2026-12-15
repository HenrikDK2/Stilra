# Files

## Launch and picker

Launch via **Mod+E**, dock or `files [path]`. Pickers share browsing. Save supports clipboard editing. Accepting or closing finalizes the result. Failed navigation preserves metadata refresh.

## Selection and views

**Ctrl+1** selects Details and **Ctrl+2** Grid. Ctrl-click toggles selection. Shift extends it. Drag empty space to select. **Ctrl+H** shows hidden files. **Ctrl+scroll** zooms.

## Navigation and devices

Navigate with breadcrumbs, **Ctrl+L** (path) or **Alt+Up** (parent). Toggle sidebar groups **Places**, **Network**, **Bookmarks** and **Devices**. **Home**/**End** reach the first/last row. **Ctrl+D** bookmarks the current folder.

## Network shares

Under **Network**, choose **Browse Network** (**Browse** in narrow sidebars). Select an SMB server and share or enter `smb://server/share` there or via **Ctrl+L**. Sign in if prompted. **Cancel** preserves your folder.

Tab to the trail, then use arrows and Enter. Discovery refreshes for 30 seconds, preserving address, selection and scroll. **Refresh** restarts discovery. Errors notify and offer **Retry**.

Mounted shares appear below Browse. Hostnames distinguish duplicate names. A check marks the current share. Its footer shows capacity when available.

Requires GVfs with SMB support. Discovery needs WSD or mDNS advertisements and permitted multicast. ZeroTier membership alone cannot publish shares. Servers control access.

## Moving and deleting

Menus and shortcuts copy, move, rename and trash. Dragging within a volume moves; across volumes copies. Ctrl forces copying; Shift moving. Permanent deletion requires confirmation; permission errors may offer Polkit administrator authentication.

Cross-filesystem moves claim and verify originals in private recovery storage before deletion. Changes or unsafe cleanup restore originals or report recovery locations. If claiming fails, both copies remain and failure is reported. Closing cancels operations.

## Opening files

Enter opens selections. **Open With** chooses apps or defaults. Images can open in the built-in viewer.
In Properties (**Alt+Enter**), hover or focus read-only values to reveal **Copy**.

## Archives

Menus compress and extract archives. AES ZIP encrypts contents only. Names and metadata remain visible. Space-limit aborts stop extraction; resolve the problem before retrying. Cancellation stays final.

## Previews

Images and videos get thumbnails. AppImage and Windows artwork previews never execute programs; unsupported files retain type icons.

See [behavior contracts](../contracts/files.md) and Files [configuration](configuration.md#defaults).
