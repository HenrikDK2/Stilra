# Design language

Apply every principle to affected surfaces; cite names in reviews.

## Principles
- **Component reuse**: search `stilra_ui` and nearby shipped surfaces first. Shared controls/views belong in `stilra_ui`; app/runtime wiring in `stilra_app`/apps. Move misplaced components when touched; extend existing widgets before adding new; review the gap. `check-ui-home` baseline only shrinks.
- **Progressive disclosure**: primary action first on open/reopen; show peer choices together; explicit details, preserve selection on close.
- **Popover composition**: same inner controls standalone/embedded, continuous host background, matching group gaps; shared status surfaces, distinct urgent/destructive states.
- **Frosted surfaces**: blur each translucent backdrop; one contour for blur, tint, border, shadow and animated clipping; crisp foreground.
- **Design tokens**: configured theme colors/radii/spacing/type; orange default accent; fixture colors only in tests.
- **Layout stability**: settle order/size/position before first paint; reserve space for late data, reorder only by user action (sort/reload); keep prior view during bounded load.
- **Grid alignment / Gestalt continuity**: align headers/cells, popovers/triggers, menus/grid; clear trigger-to-popover path.
- **Local consistency**: match nearby weight, baseline, grouping, feedback; pickers reuse Files navigation, thumbnails, selection; omit browsing-only disk/item counts.
- **Dialog action rows**: fit selector label, chevron, minimum target/insets; anchor trailing actions; primary confirm, secondary Cancel. Select File/Select Files, Open, Save, Save here according to intent; stable labels, open destination picker directly.
- **Sidebar rhythm**: quiet disclosure headers, aligned labels, single icon/chevron column, consistent expanded/collapsed gaps; hover never changes geometry.
- **8-point spacing system**: symmetric 4/8 px spacing, consistent icon/divider gaps, square chevrons, ≥24 px label/shortcut gap. Readings closer to own icon than neighbors; fit full values/units (100% battery), balanced insets.
- **Visual hierarchy / restraint**: sparse accents, light surfaces, primary buttons peer height/weight, floating toolbars hug rows; no stacked outlined settings buttons.
- **List-row settings pattern**: label left, actions beside affected item, frequent controls inline; no single-choice selectors/redundant headings.
- **Typography**: regular Inter, no substitution/heavy bold; physical-pixel baselines.
- **Iconography**: shared task-grouped vectors; accessible names, hover/keyboard labels, usable targets.
- **Affordance and signifiers**: recognizable at rest/on selection; balanced label/icon clearance; chevron toward opening; focus rings for keyboard.
- **Pointer feedback**: hand buttons, I-beam text, arrows resize; divider resize cursor persists through drag, resolves at release; disabled inert.
- **Interaction states**: ease rest/hover/press/release/focus/selection/disabled, visible press effect; late content fades without reflow.
- **Tooltips**: dashboard popover surface/radius/padding/type; only when adding information, none for idle empty items.
- **Hit targets**: control plus padding; visible subtle divider, wider hit area, stronger hover/drag cue; resize preserves sort.
- **Gesture cancellation**: release outside cancels activation; drag suppresses click; clear pressed state on end/interruption.
- **Selection and focus**: persistent consistent active choice, expose selection to accessibility; distinguish hover/focus/selection; status glyphs only independent capabilities/readings.
- **Outlines and pixel snapping**: equivalent edges share theme color/stroke; table dividers meet rules without gaps/doubles, including 1.15×.
- **Table alignment**: compact leading header inset, values directly below including numbers; reserve icon space only for icons; sort/resize preserve text edges.
- **Content-fit sizing**: related items together; separate name/control/full-reading budgets; ellipsis with hover/keyboard reveal; no horizontal scroll or empty tips.
- **Status readings**: distinguish measured value, capability, activity; consistent compact/expanded readings; estimates only from service.
- **Keyboard navigation**: every action in reading order; visible focus, restore opener on dismissal.
- **Accessible feedback**: color plus shape/icon/text; contrast on light/dark/textured/translucent backdrops.
- **Responsive layout**: long labels, larger text, narrow windows; wrap related controls, scroll, reveal truncation.
- **Task states and recovery**: distinguish loading/empty/failed; recovery beside content, preserve input.
- **Destructive actions**: name action/target, prefer undo; safe initial focus for irreversible confirm.
- **Scroll feel**: `stilra_ui::scroll::Scroller` + `stilra_app::ScrollFeed`; eased accelerating wheel, 1:1 touchpad+fling, hard clamp, keyboard/reveal glide, reduced motion jumps, no idle frames. No local scroll math: integer offset uses `ScrollDriver`, fixed rows `ScrollWindow`, menus `Menu::set_frame` + `scroll_tick`. Clip viewport; frames only while animating (`SCROLL_FRAME_NS` or `Motion::keep`).
- **Motion and continuity**: active opener anchors popover with clear gap; reverse from current state, preserve relation at edges/reduced motion.

## Review evidence
- Research comparable desktops, reuse shipped styling/content; new indicators preserve adjacent layout. New designs require owner approval.
- Capture all states at 1.15/1×/2× via `journey.shot(name)` in real Rust journeys, no temporary hooks/zoomed copies. Measure native pixels with `stilra_journey::frame`; [commands](../testing/journey.md#agent-quick-reference).
- Open exact artifact privately before handoff; check full flow, alternatives/outcomes, real input, focus/dismissal, native and 2×; fix defects and repeat. Use storyboard/clip/mockup; motion in playback/keyframes, full-output effects fullscreen, tall flows scrolled natively. Lead verifies owner's viewer.
- Handoff names approved revision, viewer/steps and simulated/source layers; implementer reproduces approved states before editing; resolve conflicts with author/lead. Compare native results side-by-side at matching scale/content, including overlays; measure deviations.
- Compare sidebar label starts, row heights, group gaps and both trailing-action insets with shipped sidebar at same scale. Compare dialog action rows against shipped dialog; vary labels/width/selection, check hierarchy/insets/gaps/clipping and mixed/max readings.
