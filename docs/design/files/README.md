# Files

The default dark theme uses a breadcrumb path above the file pane and a sidebar for Places, Bookmarks and Devices. The footer shows selection or space information and opens the operation queue.

The path uses plain regular-weight text with muted separators and a brighter current name. A soft rounded fill follows pointer hover, strengthens on press, and adds a thin accent edge for accepted drops. Crumb fills and separators align to the text's visual midline at fractional scales. An ellipsis replaces hidden middle crumbs.

Ctrl+L opens the editable path. Enter navigates and Tab completes a directory. Both accept shorthand such as `$HOME/Documents`, `${XDG_DOWNLOAD_DIR}` and `~user`. See [Files behavior](../../behavior.md#files).

## Details and grid

Details view uses regular-weight labels, sortable columns, thin separators and full-row hover. Column gaps are 28 logical pixels. Size values and the Size heading share a right edge. Modified fits the short date formats. Selected rows and drag source rows use the theme's soft fill with an 8-logical-pixel corner radius and 4-logical-pixel side insets. The fill spans all columns. Grid selection uses a subtle artwork backing and an accent filename pill. The artwork scales on press and returns to size as selection fades in over 150 ms on release. Reduced motion applies selection immediately. Grid rows show up to two filename lines. Grid columns scale with the icons, keep a 16-logical-pixel gutter and center the leftover space. Use the header icons or Ctrl+1/Ctrl+2 to switch views. The grid background menu offers sorting.

![Dark details view showing the sidebar, path and rows](main.png)

![Grid selection at 1.15 showing the icon backing and filename pill](grid.png)

## Drag feedback

During a file drag, the grabbed item's thumbnail, AppImage art or theme icon follows the pointer. Multiple items add a neutral stack with a soft shadow and an accent count badge. A regular-weight label shows the current action and a focus outline marks an accepting folder, sidebar row, breadcrumb or file pane. Hovering over a folder opens it after one second.

![Drag feedback at 1.15 showing the thumbnail, count badge, Move label, selected source rows and target outline](drag.png)

Drops default to Move on the same volume and Copy across volumes or into another client. Ctrl requests Copy, Shift requests Move, and Ctrl+Shift requests a link within the same Files window. In Bookmarks, the plus button adds the current folder and a thin line marks the insertion point when reordering.

## Properties

Properties uses an opaque neutral surface with a file icon or thumbnail, an editable name and a type and size subtitle. An accent underline marks the active tab. Shared SettingsGroup cards align labels with values and controls and use hairlines only inside cards. Actions use shared regular-weight Inter captions. Containing folder paths use a middle ellipsis when space is limited. Searchable owner and group dropdowns open below their fields with matching edges. Details shows available metadata and per-row checksum controls. The titlebar contains the window title. The footer appears only for pending permission changes. See [Files behavior](../../behavior.md#files).

## Files behavior

The shared theme supplies the panel, selection and focus colors. Files uses an opaque window by default and draws compact Frost confirmations on a child surface. Trash shows an item count and offers Empty when the count is positive. See [settings and keyboard bindings](../../behavior.md#files) and [operation lanes](../../decisions/0005-files-worker-lanes.md).

## Context menus

Files uses the shared Inter context menu. Rows are 32 logical px tall with a menu inset of 8 px, 16 px icons, an 8 px icon-to-label gap, and a 16 px right inset for shortcuts. The menu grows to keep at least 24 logical px between the label and its shortcut. Parent and child panels use opaque theme popover fill, a 1 px theme border and a 4 px shadow margin. Separators group related actions and distinguish Other application from installed handlers. Pointer hover and keyboard focus use the theme's neutral hover fill. Destructive actions use the danger color.

Open With and grid Sort by open alongside their parent menu. Left and Escape close the submenu. Files uses symbolic icons for commands and application artwork for MIME handlers.
