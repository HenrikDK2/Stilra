# Design language

Apply these principles to every surface. Cite them by name in reviews. Visual references include GNOME HIG, KDE HIG and Windows 11 Fluent.

## Principles

- **Progressive disclosure** keeps starting choices and the main action visible. Group occasional settings behind one recognizable control. Closing it restores content space and preserves selection.
- **Design tokens** come from the configured theme, including colors, radii, spacing and type. Orange is the default accent. Fixture colors belong only in tests.
- **Grid alignment / Gestalt continuity** aligns headers with cells, popovers with triggers and menu edges with the content grid. Keep the path from trigger to popover clear.
- **Local consistency** matches nearby controls in weight, baseline, grouping and feedback. File pickers reuse Files navigation, thumbnails and selection. Omit browsing-only disk and item counts.
- **Dialog action rows** fit selectors to label, chevron and shared insets while preserving the minimum target. Keep the trailing action group anchored. Use primary styling for confirmation and secondary for Cancel. Match the verb to the task. Use Select File or Select Files according to request mode, Open for opening, Save for writing, and Save here for writing to the displayed folder. Keep the label stable as selection changes. Open destination pickers directly.
- **Sidebar rhythm** uses quieter disclosure headers, aligned labels, one icon and chevron column, and consistent gaps between expanded and collapsed groups. Hover preserves row geometry.
- **8-point spacing system** uses symmetric 4/8 px spacing, consistent icon and divider gaps, square chevron segments and ≥24 px between label and shortcut. Keep each reading closer to its icon than to adjacent readings. Fit the full value and unit, including 100% battery, with balanced insets at mixed widths.
- **Visual hierarchy / restraint** keeps accents sparse, surfaces light and primary buttons at peer height and weight. Floating toolbars hug each row. Avoid stacked outlined settings buttons.
- **List-row settings pattern** places the label on the left and the value or control on the right. Omit single-option choices and combined “Label · Value” buttons.
- **Typography** uses regular Inter throughout, without font substitution or heavy bold. Snap baselines to physical pixels.
- **Iconography** uses shared vectors grouped by task. Give icon actions an accessible name, a label on hover or keyboard focus, and a usable target.
- **Affordance and signifiers** make actions recognizable at rest and over selection. Balance clearance around labels and icons, point chevrons toward opening direction and reserve focus rings for keyboard input.
- **Pointer feedback** matches the action across its hit area. Use a hand for buttons, an I-beam for selectable text and directional arrows for resize. A sortable header changes from hand to horizontal resize at the divider. Keep the resize cursor through the drag, then resolve it at release. Transition buttons on hover, press, release and exit. Disabled controls stay inert.
- **Hit targets** include the visible control and its padding. Give resizable header edges a subtle visible divider at rest, a wider hit area and a stronger cue on hover or drag. Dragging a divider preserves sort order.
- **Gesture cancellation** lets users press a button, move outside and release without activating it. Once a drag starts, suppress the underlying click. Clear pressed state when the gesture ends or is interrupted.
- **Selection and focus** keep the current selection visible as the pointer moves. Distinguish hover, keyboard focus and selection when they coincide.
- **Outlines and pixel snapping** use the same theme color and stroke weight for equivalent edges. Table header dividers meet the top and bottom rules without gaps or doubled strokes, including at 1.15×.
- **Table alignment** applies to every table. Start all headings at the same left inset within their columns and align each column’s values directly beneath its heading, including numbers. Icons, sorting and resizing preserve these text edges.
- **Content-fit sizing** fits surfaces to whole rows or tiles and avoids excess empty space.
- **Keyboard navigation** reaches every action in reading order. Keep focus visible and restore it to the opener after dismissal.
- **Accessible feedback** pairs meaningful color changes with shape, icon or text. Check contrast on light, dark and textured backdrops, including translucent surfaces.
- **Responsive layout** accommodates long labels, larger text and narrow windows. Wrap related controls together, allow scrolling and expose truncated names.
- **Task states and recovery** distinguish loading, empty and failed states. Put recovery beside the affected content and preserve input for retry.
- **Destructive actions** name the action and its target. Prefer undo for reversible changes and safe initial focus for irreversible confirmations.
- **Motion and continuity** show what changed, respond to the latest input and respect reduced motion. The final state stays clear with animations disabled.

## Review evidence

- Capture real UI with `just shot --list` and `just shot <surface> [--state X] [--renderer software|vulkan]`. Keep native 1× and 2× pixels. Add `--scale 1.15` for labeled fractional crops.
- Show the entire flow, alternatives and outcomes in one storyboard, clip or interactive mockup. Show motion in playback or key frames. Show desktop effects at full output, one readable frame at a time with fullscreen and native zoom. Tall flows scroll at native size. Lead checks the owner’s viewer before requesting approval.
- Exercise every visible control. Verify pointer feedback with real input. Record principle checks and per-side measurements.
- Compare sidebar states against the shipped sidebar at the same scale. Measure label starts, row heights, group gaps and both insets of trailing actions.
- Compare dialog action rows against a shipped dialog at normal size. Test short and long labels, narrow and wide windows, and valid and empty selections. Check primary-action hierarchy, label and chevron insets, gaps and clipping. Check grouped readings at typical, mixed and maximum widths.
