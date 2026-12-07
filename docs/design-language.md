# Design language

Every surface follows these named principles. Reviews cite them by name. Reference look: GNOME HIG, KDE HIG, Windows 11 Fluent.

## Principles

- **Progressive disclosure**: show the choices needed to start and keep the main action in reach. Put occasional settings behind one recognizable control. Closing it returns space to the content and preserves the current selection. Keep the default view compact through disclosure while preserving legible type and usable targets.
- **Design tokens**: colors, radii, spacing and type come only from `Theme` config defaults (orange accent). No hardcoded values, and no journey fixture colors (blue wallpaper, pink `#fd13b7` outline).
- **Grid alignment / Gestalt continuity**: edges share lines. Popover and menu edges align with their trigger and the content grid. Keep the path from trigger to open surface clear of unrelated toolbars. Row text aligns with column text. No columns floating apart.
- **Local consistency**: extend the visual pattern of peers in the same row or group. Match their hierarchy, baseline, grouping and interaction cues. Compare the addition in the full surface as well as in detail. Reuse the Files browsing surface for file selection, with familiar navigation, thumbnails and selection behavior. In picker mode, omit browsing-only status such as disk space and item count.
- **Dialog action rows**: size compact selectors to the displayed label, chevron, shared insets and minimum hit target. Let the row absorb spare width outside the controls. Keep the trailing action group anchored as labels change. Label the primary action with the task the user completes: Select File for a single-file request, Select Files for a multiple-file request, Open when opening a document, Save when writing it, or Save here when writing to the displayed folder. Open the destination picker directly from the action that needs it. Keep the selection label stable as the selection count changes. Use the shared primary treatment for confirmation and secondary treatment for Cancel.
- **Sidebar rhythm**: keep disclosure headers visually quieter than destinations. Align header and item labels to the same leading grid, center icons and chevrons in their shared column, and use one gap between groups in both expanded and collapsed states. Hover changes paint without moving or enlarging a row.
- **8-point spacing system**: use symmetric 4/8 px spacing, consistent icon–label and divider gaps, square chevron segments and ≥24 px between label and shortcut. For grouped readings, leave more space between readings than within each icon–value pair. Check live readings at typical, mixed-width and maximum values. Keep each icon visually tied to its value as digits change. Reserve room for wider numbers without spreading shorter readings across the spare space. Preserve balanced outer insets throughout. Size numeric readings for the complete maximum value and unit, including 100% battery.
- **Visual hierarchy / restraint**:
  - floating toolbar backgrounds hug each row of controls with consistent padding
  - accent used sparingly; no oversized accent blocks or heavy boxes and outlines
  - primary buttons match their peers' height and weight
  - no stacked outlined buttons as settings
- **List-row settings pattern** (GNOME/Fluent): settings are menu rows with the label left and the value or control right. Never "Label · Value" button text. Never single-option choices.
- **Typography**: regular-weight Inter, no fallback fonts, no heavy bold. Glyph baselines snap to whole pixels.
- **Iconography**: use the shared vector set. In icon-led interfaces, group tools by task across the whole surface. Give each icon action an accessible name and a label on hover or keyboard focus. Preserve legible targets.
- **Affordance and signifiers**: make actions recognizable at rest and on selected rows. Give icons and labels balanced clearance inside selected fills and focus outlines. Match chevrons to opening direction. Use keyboard-only focus rings and exercise every visible control.
- **Pointer feedback**: match the cursor to the action under the pointer. Use a pointing hand for buttons, an I-beam for text selection and a directional resize cursor for draggable edges. A sortable column header shows a hand over its label and a horizontal resize cursor throughout its divider hit area. Keep the resize cursor until the drag ends, then resolve the cursor at the pointer’s current position. Buttons, including icon, toolbar and row actions, transition smoothly on hover, press, release and exit. Disabled controls stay inert. Verify feedback and cursor changes with real pointer input.
- **Pixel snapping**: outlines, rounded rects and insets snap to physical pixels at every scale, 1.15 included. Strokes stay uniform on all sides, and nothing clips.
- **Content-fit sizing**: surfaces size to their content in whole units, such as whole rows of tiles. No big empty boxes, and no partly cut items in the initial view.
- **Keyboard navigation**: give each action a keyboard path. Move focus in reading order, keep the focused control visible, and return focus to the opener when a dialog or popover closes.
- **Accessible feedback**: pair meaningful color changes with a shape, icon or text cue. Keep text, controls and focus indicators legible over light, dark and textured content, including translucent surfaces.
- **Responsive layout**: test with long names, larger text and the narrowest supported window. Let related controls wrap together and long lists scroll. Keep essential actions reachable and provide a way to read truncated names.
- **Task states and recovery**: distinguish loading, empty results and failure. When recovery is possible, explain the next action near the affected content and preserve input and selection for retry.
- **Destructive actions**: name the action and what it affects. Prefer undo for reversible changes. When an irreversible action needs confirmation, give initial focus to a safe choice.
- **Motion and continuity**: use transitions to show where content went or which state changed. Rapid navigation should respond to the latest input. Respect reduced motion and keep the final state understandable with animation disabled.

## Review evidence

- Crops are unresampled physical pixels, cropped and never resized. Overviews and 2× details come from captures at output scale 1 and 2. Fractional checks are native 1.15 crops labeled as such. Backdrops come from the real current UI (`just shot`).
- Run `just shot --list` for surfaces and states. Use `just shot <surface> [--state X] [--renderer software|vulkan]` for both crops, or add `--scale 1.15` for a labeled fractional crop.
- Keep per-side measurements and principle checks with review evidence.
- One storyboard, clip or interactive mockup spans first input, choices, affected alternatives and visible outcomes. Show motion in playback or key frames and desktop effects at full output.
- Present each state at readable control and text size in the owner's viewer. Page through full-output states individually with fullscreen and native-size zoom. For tall flows, allow scrolling at native size. Lead checks the delivered view before requesting approval.
- For sidebar changes, compare adjacent expanded and collapsed groups against the current sidebar at the same scale. Measure label starts, row heights, group gaps and both insets of trailing controls before owner review.
- For dialog action rows, compare the whole row at normal size with a shipped native dialog. Check the shortest and longest supported labels at narrow and wide widths, with and without a valid selection. In native detail, measure from the control edges to the label and chevron as well as the gap between them. Return the draft for revision if a short value floats in a stretched box, a long value clips, or the enabled primary action is hard to distinguish at rest.
