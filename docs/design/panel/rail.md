# Rail

Workspace pills show the active workspace, occupied workspaces and an available empty slot. The dock launches bookmarked apps and activates open windows. An app's context menu lists its windows. The LIVE chip appears above the status group during a share.

The dock uses the window's icon first, then the desktop entry, running AppImage artwork, a themed app icon or initials.

Dock and tray context menus open to the right of their rail tiles and use the shared rounded menu with opaque popover fill, a thin border and a shadow. The dock starts with an app launcher row and groups window and pin actions below it. Tray submenus open beside the parent.
A valid Wayland drag opens one slot at the pointer in the pinned group. Neighboring tiles ease into position over 150 ms. The ghost scales to the size of the neighboring app icons. A small accent plus in its lower-right corner marks an external file drag as a new pin. Leaving closes the slot, and dropping settles the pinned tile into the same position. An invalid drag leaves the layout in place and shows no-drop feedback at the pointer. The reduced-motion setting applies to both opening and closing.

Hover a running app for 500 ms to open its frosted window previews. The preview popup uses 12 px rounded corners as an exception to the square rail popups. Its 8 px inset surrounds cards with an app icon and title above each 214×134 aspect-fit image. Hover shows a close button and gives the item a soft rounded fill, also used for keyboard selection. The images update without moving the cards.

Tray icons sit directly on the rail above the system indicators. Full-color icons keep their colors. Symbolic icons use the theme foreground. Passive and hidden items are omitted. Hover opens a shared `Tooltip`. Click activates the item or opens its menu, and right-click opens its context menu.

Up to seven visible tray items and system indicators share one column with a stacked clock. At eight they switch to a compact two-column grid with a one-line clock. The clock and chevron stay anchored as items come and go. The chevron opens [Quick Settings](dashboard.md). The clock shows the date on hover and opens the calendar on click.

Headless status crops at 1.15 scale.

![Seven items in one column above the stacked clock](rail.png)
![Eight items in two columns above the one-line clock](compact.png)
