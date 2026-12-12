# Design language

Apply every principle to affected surfaces; cite names in reviews.

## Principles

Full design contract: core and all groups below.

### Core principles

Apply all affected principles, including nested/shared components; cite names in reviews. Before editing or reviewing, load `design.core` plus `design.popovers` for popovers, menus, dialogs, tooltips or pickers; `design.lists` for sidebars, lists, grids, tables, settings, sizing or readings; `design.scroll` for scrolling. If unsure, load full `design.principles`.

- **Component reuse**: search stilra_ui and shipped surfaces first; extend before adding. Shared controls/views in stilra_ui, wiring in stilra_app/apps. Move misplaced components when touched; review gaps. check-ui-home baseline only shrinks.
- **Progressive disclosure**: primary action first on open/reopen; peer choices together; explicit details, selection persists on close.
- **Frosted surfaces**: blur every translucent backdrop; one contour for blur/tint/border/shadow/animated clip; crisp foreground.
- **Design tokens**: configured colors/radii/spacing/type; orange default accent; fixture colors test-only.
- **Layout stability**: settle order/size/position before first paint; reserve for late data, reorder only by user sort/reload; retain prior view during bounded load.
- **Grid alignment / Gestalt continuity**: align headers/cells, popovers/triggers, menus/grid; clear trigger-to-popover path.
- **Local consistency**: match nearby weight/baseline/grouping/feedback; pickers reuse Files navigation/thumbnails/selection, omit browsing-only disk/item counts.
- **8-point spacing system**: symmetric 4/8 px, consistent icon/divider gaps, square chevrons, ≥24 px label/shortcut gap. Readings closer to own icon; fit full values/units (100% battery); balanced insets.
- **Visual hierarchy / restraint**: sparse accents, light surfaces, peer primary button height/weight, floating tools hug rows; no stacked outlined settings buttons.
- **Typography**: regular Inter, no substitution/heavy bold; physical-pixel baselines.
- **Iconography**: shared task-grouped vectors; accessible names, hover/keyboard labels, usable targets.
- **Affordance and signifiers**: recognizable at rest/selection; balanced label/icon clearance; chevron toward opening; visible keyboard focus.
- **Pointer feedback**: hand buttons, I-beam text, arrows resize; divider resize cursor persists through drag, resolves on release; disabled inert.
- **Interaction states**: ease rest/hover/press/release/focus/selection/disabled; visible press; late content fades without reflow.
- **Hit targets**: control + padding; subtle divider, wider hit area, stronger hover/drag; preserve sort on resize.
- **Gesture cancellation**: release outside cancels activation; drag suppresses click; clear pressed on end/interruption.
- **Selection and focus**: persistent accessible choice; distinct hover/focus/selection; status glyphs only independent capabilities/readings.
- **Outlines and pixel snapping**: equivalent edges share theme color/stroke; table dividers meet rules without gaps/doubles, incl. 1.15×.
- **Keyboard navigation**: every action in reading order; visible focus, restore opener on dismiss.
- **Accessible feedback**: color + shape/icon/text; contrast on light/dark/textured/translucent backdrops.
- **Responsive layout**: long labels, larger text, narrow windows; wrap related controls, scroll, reveal truncation.
- **Task states and recovery**: distinct loading/empty/failed; recovery beside content, preserve input.
- **Destructive actions**: name action/target, prefer undo; safe initial focus for irreversible confirm.

### Popovers and dialogs

- **Popover composition**: same controls standalone/embedded; continuous background, matching group gaps. Shared status surfaces; distinct urgent/destructive states.
- **Dialog action rows**: fit selector label, chevron, minimum target/insets; anchor trailing actions, primary confirm/secondary Cancel. Select File/Select Files, Open, Save, Save here by intent; stable labels, direct destination picker.
- **Tooltips**: dashboard popover surface/radius/padding/type; only useful information, none for idle empty items.
- **Motion and continuity**: popover anchored to active opener with clear gap; reverse from current state, preserve relation at edges/reduced motion.

### Lists, tables and settings

- **Sidebar rhythm**: quiet disclosure headers, aligned labels, one icon/chevron column, consistent open/closed gaps; hover never changes geometry.
- **List-row settings pattern**: label left, actions beside item, frequent controls inline; no one-choice selectors/redundant headings.
- **Table alignment**: compact leading header inset, values directly below incl. numbers; icon space only for icons; sort/resize preserve text edges.
- **Content-fit sizing**: related items together; separate name/control/full-reading budgets; ellipsis with hover/keyboard reveal; no horizontal scroll/empty tips.
- **Status readings**: distinguish value/capability/activity; consistent compact/expanded readings; estimates only from service.

### Scroll behavior

- **Scroll feel**: stilra_ui::scroll::Scroller + stilra_app::ScrollFeed; eased accelerating wheel, 1:1 touchpad+fling, hard clamp, keyboard/reveal glide, reduced motion jumps, no idle frames. No local scroll math: integer offset ScrollDriver, fixed rows ScrollWindow, menus Menu::set_frame + scroll_tick. Clip viewport; frames only during animation (SCROLL_FRAME_NS or Motion::keep).

## Review evidence
- Research comparable desktops; reuse shipped style/content. New indicators preserve adjacent layout; new designs need owner approval.
- All states at 1.15/1×/2× via `journey.shot(name)` in real Rust journeys, no temporary hooks/zoomed copies. Native pixel measures: `stilra_journey::frame`; [commands](../testing/journey.md#agent-quick-reference).
- Open exact artifact privately before handoff; check full flow, alternatives/outcomes, real input, focus/dismissal, native and 2×; fix/recheck. Storyboard/clip/mockup; motion in playback/keyframes, full-output effects fullscreen, tall flows scrolled natively. Lead verifies owner's viewer.
- Handoff: approved revision, viewer/steps, simulated/source layers. Reproduce approved states before editing; resolve conflicts with author/lead. Compare matching scale/content side by side incl. overlays; measure deviations.
- Match shipped sidebar at same scale: label starts, row heights, group gaps, both trailing-action insets. Match dialog action rows; vary labels/width/selection, check hierarchy/insets/gaps/clipping and mixed/max readings.
