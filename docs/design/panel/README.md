# wm side panel: final design

Files: `mockup.html` (open with `?theme=light|dark`, `?state=expanded` or `?state=rail`), `dark.png` and `light.png` (drawer opened from the status group), and `expanded.png` (drawer opened from the clock, with a volume popover).

Interaction spec for status group, clock, calendar popup, dashboard and detail views: [dashboard.md](dashboard.md).
Rail interaction design (switcher, apps, popups): [rail.md](rail.md).

**Layout.** A 72 px rail sits 8 px from the left, top and bottom edges with 20 px corners. Its exclusive zone is 80 px, about 4% of a 1920 px screen. From top to bottom it holds:
- a workspace switcher: one column of 40x24 px pills for the occupied and active workspaces plus one empty slot
- a separator and the app section: 44 px tiles for bookmarked apps, then running apps
- a flexible gap
- the status group (Wi-Fi, Ethernet, VPN, Bluetooth, volume, brightness, notifications, battery, drawer chevron)
- the stacked mono clock

The drawer is 332 px wide and sits 8 px right of the rail, anchored to the bottom, with its height fitted to its content. Popovers are 304 px wide.

**Grid and spacing.** 4 px grid with steps of 2, 4, 6, 8, 10, 12 and 14 px. Drawer padding is 14 px, the gap between drawer cards is 8 px, and card padding is 12 px. Corner radii are 20 px (surfaces), 18 px (popovers), 14 px (cards and tiles) and 8 to 10 px (buttons and cells).

**Type.** Font order is Inter, Cantarell, Noto Sans (the only one installed here), then system-ui. Mono is Noto Sans Mono, used for numbers, workspace IDs and times. Sizes: drawer clock 46 px light with an accent colon; rail clock 20 px mono semibold; headings 13 to 14 px at weight 650; body 12.5 to 13 px; secondary text 11 to 11.5 px; labels 10 to 10.5 px.

**Colour tokens (dark / light).**
- Accent fill: `#f5a524` / `#e8930c`, with ink `#1c1200` on top.
- Accent text: `#f7b54a` / `#965000`, which passes AA on the glass.
- Accent soft: amber at 16% / 18% opacity.
- Text levels 1, 2 and 3: `#eceef2 #b6bcc8 #8e95a3` / `#14161b #424856 #5d6473`. Level 3 is about 5.5:1 against the glass.
- Glass: `rgba(20,22,28,.78)` / `rgba(250,250,252,.80)`. Popover glass: `.92` / `.94`.
- Cards: white at 5.5% / 66%. Hover: 9% / 8% overlay. Separators: 9% / 10%.

**Material.** Background blur is 28 px with saturation 1.5. Each surface has a 1 px hairline border and a 1 px inner top highlight. Shadows: `0 18px 50px` on surfaces and a smaller `0 14px 36px` on floats. Glass opacity is kept between 0.78 and 0.94 so text stays AA over busy windows, and frost comes from the blur, not from lowering the opacity.

**States.**
- Hover: neutral 8 to 9% overlay.
- Keyboard focus: 2 px accent-text outline with a 2 px offset.
- Active workspace: solid accent fill.
- Switcher pills have three levels. Empty slot: 3.5% fill, a hairline outline and text level 3. Occupied: 10 to 11% fill, text level 1 and a 4 px dot in the top-right corner. Active: as above.
- Toggles: on is an accent icon square on a tinted tile; off is neutral; unavailable is muted with a slash (Ethernet).
- Open: the accent tint plus a 1.5 px inset accent ring, used for the Wi-Fi chevron, the output-device button and the rail icon that owns a popover.
- Origin tint: whichever rail control opened the drawer stays tinted (the status group or the clock).
- App section: the focused app gets a 20 px accent bar on the rail edge, a running app gets a 6 px bar, and an app with two windows gets two dots.

**Interactions.**
- Opening the drawer from the status group shows the full quick-settings tiles and the compact calendar (week strip and the current event). Media, notifications and System are shown as single collapsed rows.
- Opening it from the clock shows the full month grid with week numbers and agenda, and expands notifications with Reply and Mark read buttons. Quick settings shrink to one row of icon toggles.
- Chevrons open detail. If an xdg_popup fits on screen, it is placed 10 px right of its host surface with a 12 px notch aimed at the control, as in the volume popover in `expanded.png`. Inside the drawer, where a popup would overflow, the detail expands inline instead, like the Wi-Fi list.
- Hovering a workspace shows a preview with a layout sketch, its mode and the shortcut. The preview is clamped below window title bars.
- Keyboard: Super+1-9/0 switches workspaces. Super+N opens the drawer from the clock, and Super+S from the status group. Arrow keys move focus within a grid, Enter or Space toggles, Right or Enter on a chevron expands, and Esc closes the innermost open surface.

**Layer-shell mapping.** The panel is one `zwlr_layer_surface_v1` on the top layer, anchored LEFT|TOP|BOTTOM with 8 px margins and `exclusive_zone = 80`. Opening the drawer resizes the surface to 72 + 8 + 332 = 412 px, so tiled windows are not reflowed. Keyboard interactivity is on-demand. The blur region is set to the rounded glass rects of the rail and the drawer, using wm's blur/frost pass over the region behind those translucent pixels. Popovers and the workspace preview are `xdg_popup` children with their own blur regions, because blurring nested inside the drawer would not reach the desktop behind it.
