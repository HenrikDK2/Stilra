# Design language

Apply these principles to every surface. Cite them by name in reviews.

## Principles

- **Component reuse** comes before new design. Every UI component lives in one crate, `stilra_ui`; `stilra_app` and the apps hold runtime and wiring only, and a component found elsewhere moves there when touched; `check-ui-home` (lint) fails new ones outside it and lets its baseline only shrink. Search `stilra_ui` widgets and the nearest existing surface first; build each view from shared buttons, rows, fields, menus, cards and dialog shells. Extend a shared component when it nearly fits. Add a new one only when none can serve, place it in `stilra_ui` and name the gap in the review.
- **Progressive disclosure** puts the primary action first on open and reopen. Show peer choices together when they fit. Make details explicit and preserve selection when they close.
- **Popover composition** reuses the same inner controls in standalone and embedded views. Keep the host background continuous around embedded groups and match the gaps on both sides to neighboring groups. Use shared surfaces for status and keep urgent states and destructive actions distinct.
- **Frosted surfaces** blur the backdrop of each translucent surface. Use one contour for blur, tint, border, shadow and animated clipping. Keep foreground text, icons and focus marks crisp.
- **Design tokens** come from the configured theme, including colors, radii, spacing and type. Orange is the default accent. Fixture colors belong only in tests.
- **Layout stability** settles order, size and position before a view first appears. Late data, such as measured sizes, thumbnails or icons, fills reserved space without moving other content. Content reorders only on a user action such as a re-sort or reload. Keep the previous view up while the next one resolves, within a bounded wait.
- **Grid alignment / Gestalt continuity** aligns headers with cells, popovers with triggers and menu edges with the content grid. Keep the path from trigger to popover clear.
- **Local consistency** matches nearby controls in weight, baseline, grouping and feedback. File pickers reuse Files navigation, thumbnails and selection. Omit browsing-only disk and item counts.
- **Dialog action rows** fit selectors to label, chevron, minimum target and shared insets. Anchor trailing actions. Use primary confirmation and secondary Cancel. Match verbs to intent: Select File/Select Files by request mode, Open for opening, Save for writing, Save here for the displayed folder. Keep labels stable. Open destination pickers directly.
- **Sidebar rhythm** uses quieter disclosure headers, aligned labels, one icon and chevron column, and consistent gaps between expanded and collapsed groups. Hover preserves row geometry.
- **8-point spacing system** uses symmetric 4/8 px spacing, consistent icon and divider gaps, square chevron segments and ≥24 px between label and shortcut. Keep each reading closer to its icon than to adjacent readings. Fit the full value and unit, including 100% battery, with balanced insets at mixed widths.
- **Visual hierarchy / restraint** keeps accents sparse, surfaces light and primary buttons at peer height and weight. Floating toolbars hug each row. Avoid stacked outlined settings buttons.
- **List-row settings pattern** places the label on the left and actions beside the item they affect. Keep frequent controls inline. Omit single-option choices and redundant headings.
- **Typography** uses regular Inter throughout, without font substitution or heavy bold. Snap baselines to physical pixels.
- **Iconography** uses shared vectors grouped by task. Give icon actions an accessible name, a label on hover or keyboard focus, and a usable target.
- **Affordance and signifiers** make actions recognizable at rest and over selection. Balance clearance around labels and icons, point chevrons toward opening direction and reserve focus rings for keyboard input.
- **Pointer feedback** matches the hit area: hand for buttons, I-beam for selectable text, directional arrows for resize. Sortable headers switch to horizontal resize at the divider, retain it through drag and resolve it on release. Disabled controls stay inert.
- **Interaction states** always transition: every interactive element eases between rest, hover, press, release, focus, selection and disabled, with a visible press effect; nothing snaps. Late content (sizes, thumbnails, counts) fades in without shifting layout.
- **Tooltips** share the dashboard popover surface, radius, padding and type. Show one only when it adds what is not already visible; idle items with nothing to say get none.
- **Hit targets** include the visible control and its padding. Give resizable header edges a subtle visible divider at rest, a wider hit area and a stronger cue on hover or drag. Dragging a divider preserves sort order.
- **Gesture cancellation** lets users press a button, move outside and release without activating it. Once a drag starts, suppress the underlying click. Clear pressed state when the gesture ends or is interrupted.
- **Selection and focus** use a consistent, persistent row treatment for the active choice. Expose selection to assistive technology. Distinguish hover and focus from selection, and reserve status glyphs for independent capabilities or measurements.
- **Outlines and pixel snapping** use the same theme color and stroke weight for equivalent edges. Table header dividers meet the top and bottom rules without gaps or doubled strokes, including at 1.15×.
- **Table alignment** uses a compact leading inset for headings and aligns values directly beneath them, including numbers. Reserve icon space only where icons appear. Sorting and resizing preserve these text edges.
- **Content-fit sizing** shows related items together. Budget space separately for names, controls and full readings. Ellipsize overflowing names and reveal them on hover or keyboard focus. Keep controls reachable without horizontal scrolling and omit empty tips.
- **Status readings** distinguish measured values, available capabilities and current activity. Keep compact and expanded readings consistent. Show estimates only when the service supplies them.
- **Keyboard navigation** reaches every action in reading order. Keep focus visible and restore it to the opener after dismissal.
- **Accessible feedback** pairs meaningful color changes with shape, icon or text. Check contrast on light, dark and textured backdrops, including translucent surfaces.
- **Responsive layout** accommodates long labels, larger text and narrow windows. Wrap related controls together, allow scrolling and expose truncated names.
- **Task states and recovery** distinguish loading, empty and failed states. Put recovery beside the affected content and preserve input for retry.
- **Destructive actions** name the action and its target. Prefer undo for reversible changes and safe initial focus for irreversible confirmations.
- **Scroll feel** is owned by `stilra_ui::scroll::Scroller`, fed by `stilra_app::ScrollFeed`: eased, accelerating wheel notches; 1:1 touchpad with fling; hard clamp at the ends; keyboard and reveal scrolls glide; reduced motion jumps; idle costs no frames. Surfaces add no scroll math of their own: a surface with its own integer offset uses `stilra_app::ScrollDriver`, fixed-pitch row lists use `stilra_ui::widgets::ScrollWindow`, menus use `Menu::set_frame` plus `scroll_tick`. Paint clipped to the viewport; ask for frames (`SCROLL_FRAME_NS` deadline or `Motion::keep`) only while the scroll animates.
- **Motion and continuity** anchor a popover to its visibly active source with a clear gap. Reverse the transition from its current position when input changes. Keep the relationship clear at screen edges and with reduced motion.

## Review evidence

- Research how established desktops solve the surface before designing. Reuse section content and styling; adding an indicator preserves adjacent layout.
- Capture every state (1.15, 1× and 2×) with `journey.shot(name)` in the Rust journey case, never temporary hooks or zoomed copies; see [journey quick reference](../testing/journey.md#agent-quick-reference). Crop and measure with the `stilra_journey::frame` helpers. Keep native pixels.
- Before each handoff, privately open the exact artifact in its intended viewer. Check each state against the brief at native size and 2×; exercise paths, focus and dismissal. Label simulations, fix defects and repeat.
- Show the full flow, alternatives and outcomes in one storyboard, clip or interactive mockup. Show motion in playback or key frames. Present desktop effects at full output with fullscreen and native zoom; scroll tall flows at native size. Lead verifies the owner’s viewer.
- The handoff names the approved revision, viewer entry point and steps to reach each state. Label source layers and simulated behavior. Before editing, the implementer opens that revision and reproduces the rendered states. Resolve missing or conflicting details with the author or lead.
- Compare native output side by side with those states at matching scale and content, including overlays. Exercise visible controls with real input and measure discrepancies.
- Compare sidebar states against the shipped sidebar at the same scale. Measure label starts, row heights, group gaps and both insets of trailing actions.
- Compare action rows with a shipped dialog at normal size. Vary label length, window width and selection validity. Check primary hierarchy, label/chevron insets, gaps and clipping. Test grouped readings at typical, mixed and maximum widths.
- Obtain owner approval for new designs; identify the approved artifact and verify the implementation against it.
