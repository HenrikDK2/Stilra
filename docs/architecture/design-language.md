# Design language

## Principles

Full contract: core and all groups.

### Core principles

Apply all affected principles, including nested/shared components; cite rule names in reviews. Before edits/review, load `design.core` plus `design.popovers` (popovers/menus/dialogs/tooltips/pickers), `design.lists` (sidebars/lists/grids/tables/settings/sizing/readings), `design.scroll` (scrolling) as affected. If unsure, load all `design.principles`.

- **Component reuse**: map controls to shared stilra_ui widgets before building views; extend widgets first for missing capabilities. Widgets own internal layout, hit testing, styling, focus, selection and transition rendering. Apps supply data/actions/state; stilra_app owns common wiring. Reject local copies, including theme overrides recreating states; no check-ui-home exceptions.
- **Progressive disclosure**: primary action first on open/reopen, peer choices together; explicit details, keep selection on close.
- **Frosted surfaces**: blur every translucent backdrop; one contour for blur/tint/border/shadow/animated clip; crisp foreground.
- **Design tokens**: use configured colors/radii/spacing/type; default accent orange; fixture colors test-only.
- **Layout stability**: set order/size/position before paint; reserve space for late data. Reorder only on user sort/reload; keep old view during bounded load.
- **Grid alignment / Gestalt continuity**: align headers/cells, popovers/triggers, menus/grid; clear trigger-to-popover path.
- **Local consistency**: match nearby weight/baseline/groups/feedback. Pickers reuse Files navigation/thumbnails/selection; omit browsing-only disk/item counts.
- **8-point spacing system**: symmetric 4/8 px, consistent icon/divider gaps, square chevrons, ≥24 px label/shortcut gap. Readings closer to own icon; fit full values/units (100% battery); balanced insets.
- **Shared gutters**: align visible left/right edges of stacked cards, toolbars and panels.
- **Stacked content**: consistent gaps between distinct elements, balanced group padding. Expand containers on wrap/growth. For both rules, check visible edges and equal gaps at narrow/wide sizes, fractional scales and selected states.
- **Visual hierarchy / restraint**: few accents, light surfaces, equal peer primary button height/weight, floating tools hug rows; no stacked outlined settings buttons.
- **Typography**: regular Inter, no substitutes/heavy bold; physical-pixel baselines.
- **Iconography**: shared task-grouped vectors; accessible names, hover/keyboard labels, usable targets.
- **Affordance and signifiers**: recognizable at rest/selected; balanced label/icon gaps; chevron toward opening.
- **Pointer feedback**: hand buttons, I-beam text, resize arrows. Keep divider resize cursor through drag, resolve on release; disabled inert.
- **Interaction states**: ease rest/hover/press/release/focus/selection/disabled; visible press; late content fades without reflow.
- **Motion by default**: short, smooth view/menu/selection/live-update transitions. Respond immediately; new input redirects without jumps. Respect reduced motion; no frames at rest. Verify smoothness under load and CPU/RAM costs.
- **Hit targets**: control + padding; subtle divider, wider hit area, stronger hover/drag; preserve sort on resize.
- **Gesture cancellation**: release outside cancels activation; drag suppresses click; clear pressed on end/interruption.
- **Selection and focus**: keep accessible choice; distinct hover/focus/selection; status icons only for independent capabilities/readings.
- **Outlines and pixel snapping**: equivalent edges share theme color/stroke; table dividers meet rules without gaps/doubles, incl. 1.15×.
- **Keyboard navigation**: every action in reading order; visible keyboard focus, restore opener on dismiss.
- **Accessible feedback**: color + shape/icon/text; contrast on light/dark/textured/translucent backdrops.
- **Responsive layout**: fit long labels, larger text, narrow windows; wrap related controls, scroll, reveal cut text.
- **Task states and recovery**: distinguish loading/empty/error; recovery beside content, keep input.
- **Destructive actions**: name action/target, prefer undo; safe initial focus for irreversible confirm.

### Popovers and dialogs

- **Popover composition**: same controls alone/embedded; continuous background, matching group gaps. Shared status surfaces, distinct urgent/destructive states.
- **Context menus**: reuse Files' toolkit component (layout/paint/interaction). Compare native menus across apps side by side at the same scale: divider weight, group gaps, icon/label alignment, interaction states.
- **Dialog action rows**: fit selector label, chevron, minimum target/insets; anchor trailing actions, primary confirm/secondary Cancel. Select File/Select Files, Open, Save, Save here by intent; stable labels, direct destination picker.
- **Tooltips**: dashboard popover surface/radius/padding/type; useful info only, none for idle empty items.
- **Motion and continuity**: anchor popover to active opener with clear gap; reverse from current state, maintain anchor at edges/reduced motion.

### Lists, tables and settings

- **Sidebar rhythm**: quiet disclosure headers, aligned labels, one icon/chevron column, consistent open/closed gaps; hover never changes geometry.
- **List-row settings pattern**: label left, actions beside item, frequent controls inline; no one-choice selectors/redundant headings.
- **Table alignment**: left-align every header (including numeric) with consistent inset; sort arrows after labels. Values under headings; verify whole-row alignment before/after sorting or resizing.
- **Header focus**: outlines align with column dividers, never text bounds; pad labels/sort arrows inside. Keyboard-focus each header before/after resizing at 1×, 1.15× and 2×. Reject clipping, gaps and double strokes.
- **Content-fit sizing**: group related items; separate name/control/full-reading budgets; ellipsis with hover/keyboard reveal; no horizontal scroll/empty tips.
- **Status readings**: distinguish value/capability/activity; consistent compact/expanded readings; estimates only from service.

### Scroll behavior
- **Text at scroll boundaries**: fully readable headings/labels with padding clear of pinned controls; no clipped glyphs in settled views. Inspect both edges after wheel scrolling, Home, End, Page Up/Down, focus changes and resizing at 1×, 1.15× and 2×. Regression check any clipping found.
- **Scroll feel**: stilra_ui::scroll::Scroller + stilra_app::ScrollFeed; eased accelerating wheel, 1:1 touchpad+fling, hard clamp, keyboard/reveal glide, reduced motion jumps. No local scroll math: integer offset ScrollDriver, fixed rows ScrollWindow, menus Menu::set_frame + scroll_tick. Clip viewport; schedule frames only during animation (SCROLL_FRAME_NS or Motion::keep).

## Review evidence
- Research comparable desktops; reuse shipped style/content. New indicators preserve adjacent layout; new designs need owner approval.
- All states at 1.15/1×/2×: `journey.shot(name)` in real Rust journeys. No temporary hooks/zoomed copies. Measure native pixels: `stilra_journey::frame`; [commands](../testing/journey.md#agent-quick-reference).
- Privately open exact artifact before handoff: full flow, alternatives/outcomes, real input, focus/dismissal, native and 2×; fix/recheck. Storyboard/clip/mockup: motion in playback/keyframes, full-output effects fullscreen, tall flows natively scrolled. Lead verifies owner's viewer.
- Handoff: approved revision, viewer/steps, simulated/source layers. Reproduce approved states before edits; resolve conflicts with author/lead. Compare same scale/content side by side (incl. overlays); measure deviations.
- Match shipped sidebar at same scale: label starts, row heights, group gaps, both trailing-action insets. Match dialog action rows; vary labels/width/selection; check hierarchy/insets/gaps/clipping and mixed/max readings.
