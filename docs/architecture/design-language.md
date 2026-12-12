# Design language

Apply all affected principles; cite names in reviews.

## Principles

Full contract: core and all groups.

### Core principles

Include nested/shared components; cite rule names in reviews. Before edits/review, load `design.core` and groups: `design.popovers` for popovers, menus, dialogs, tooltips, pickers; `design.lists` for sidebars, lists, grids, tables, settings, sizing, readings; `design.scroll` for scrolling. If unsure, load all `design.principles`.

- **Component reuse** — Before building a view, map each control to a shared stilra_ui widget. Extend it first if anything is missing. The widget owns internal layout, hit testing, styling, focus, selection and transition rendering. Apps supply data, actions and state. Keep common wiring in stilra_app. Reject local copies of widget behavior, including theme overrides that recreate states. Keep check-ui-home free of exceptions.
- **Progressive disclosure**: primary action first on open/reopen, peer choices together; explicit details, keep selection on close.
- **Frosted surfaces**: blur every translucent backdrop; one contour for blur/tint/border/shadow/animated clip; crisp foreground.
- **Design tokens**: use configured colors/radii/spacing/type; default accent orange; fixture colors test-only.
- **Layout stability**: set order/size/position before paint; reserve space for late data. Reorder only on user sort/reload; keep old view during bounded load.
- **Grid alignment / Gestalt continuity**: align headers/cells, popovers/triggers, menus/grid; clear trigger-to-popover path.
- **Shared gutters** — Align the visible left and right edges of stacked cards, toolbars and panels. Check equal gaps at narrow and wide sizes, including fractional scale and selected states.
- **Local consistency**: match nearby weight/baseline/groups/feedback. Pickers reuse Files navigation/thumbnails/selection; omit browsing-only disk/item counts.
- **8-point spacing system**: symmetric 4/8 px, consistent icon/divider gaps, square chevrons, ≥24 px label/shortcut gap. Readings closer to own icon; fit full values/units (100% battery); balanced insets.
- **Stacked content** — Leave clear, consistent space between distinct elements and balanced padding around the group. When content wraps or grows, expand the container to preserve those gaps. Check visible edges at narrow widths and fractional scales.
- **Visual hierarchy / restraint**: few accents, light surfaces, equal peer primary button height/weight, floating tools hug rows; no stacked outlined settings buttons.
- **Typography**: regular Inter, no substitutes/heavy bold; physical-pixel baselines.
- **Iconography**: shared task-grouped vectors; accessible names, hover/keyboard labels, usable targets.
- **Affordance and signifiers**: recognizable at rest/selected; balanced label/icon gaps; chevron toward opening; visible keyboard focus.
- **Pointer feedback**: hand buttons, I-beam text, resize arrows. Keep divider resize cursor through drag, resolve on release; disabled inert.
- **Interaction states**: ease rest/hover/press/release/focus/selection/disabled; visible press; late content fades without reflow.
- **Motion by default**: use short, smooth transitions for view changes, menus, selection and live updates. Respond immediately and let new input redirect motion without jumps. Respect reduced motion, stop scheduling frames at rest and verify smoothness under load, including CPU and RAM costs.
- **Hit targets**: control + padding; subtle divider, wider hit area, stronger hover/drag; preserve sort on resize.
- **Gesture cancellation**: release outside cancels activation; drag suppresses click; clear pressed on end/interruption.
- **Selection and focus**: keep accessible choice; distinct hover/focus/selection; status icons only for independent capabilities/readings.
- **Outlines and pixel snapping**: equivalent edges share theme color/stroke; table dividers meet rules without gaps/doubles, incl. 1.15×.
- **Keyboard navigation**: every action in reading order; visible focus, restore opener on dismiss.
- **Accessible feedback**: color + shape/icon/text; contrast on light/dark/textured/translucent backdrops.
- **Responsive layout**: fit long labels, larger text, narrow windows; wrap related controls, scroll, reveal cut text.
- **Task states and recovery**: distinguish loading/empty/error; recovery beside content, keep input.
- **Destructive actions**: name action/target, prefer undo; safe initial focus for irreversible confirm.

### Popovers and dialogs

- **Popover composition**: same controls alone/embedded; continuous background, matching group gaps. Shared status surfaces, distinct urgent/destructive states.
- **Context menus** — Use the same toolkit component as Files for layout, painting and interaction. Compare native menus from different apps side by side at the same scale. Check divider weight, group gaps, icon and label alignment, and interaction states.
- **Dialog action rows**: fit selector label, chevron, minimum target/insets; anchor trailing actions, primary confirm/secondary Cancel. Select File/Select Files, Open, Save, Save here by intent; stable labels, direct destination picker.
- **Tooltips**: dashboard popover surface/radius/padding/type; useful info only, none for idle empty items.
- **Motion and continuity**: popover anchored to active opener with clear gap; reverse from current state, preserve relation at edges/reduced motion.

### Lists, tables and settings

- **Sidebar rhythm**: quiet disclosure headers, aligned labels, one icon/chevron column, consistent open/closed gaps; hover never changes geometry.
- **List-row settings pattern**: label left, actions beside item, frequent controls inline; no one-choice selectors/redundant headings.
- **Table alignment**: left-align every header, including numeric columns, with a consistent inset. Place sort arrows after labels. Keep values under their headings and verify alignment across the whole row before and after sorting or resizing.
- **Header focus**: align focus outlines with column dividers, never text bounds. Keep labels and sort arrows inside with padding. Focus each header using the keyboard before and after resizing at 1×, 1.15× and 2×. Reject clipping, gaps and double strokes.
- **Content-fit sizing**: related items together; separate name/control/full-reading budgets; ellipsis with hover/keyboard reveal; no horizontal scroll/empty tips.
- **Status readings**: distinguish value/capability/activity; consistent compact/expanded readings; estimates only from service.

### Scroll behavior
- **Text at scroll boundaries** — Keep headings and labels fully readable with padding clear of pinned controls. Reject clipped glyphs in settled views. Inspect both viewport edges after wheel scrolling, Home, End, Page Up/Down, focus changes and resizing at 1×, 1.15× and 2×. Include a regression check for any clipping found.

- **Scroll feel**: stilra_ui::scroll::Scroller + stilra_app::ScrollFeed; eased accelerating wheel, 1:1 touchpad+fling, hard clamp, keyboard/reveal glide, reduced motion jumps, no idle frames. No local scroll math: integer offset ScrollDriver, fixed rows ScrollWindow, menus Menu::set_frame + scroll_tick. Clip viewport; frames only during animation (SCROLL_FRAME_NS or Motion::keep).

## Review evidence
- Research comparable desktops; reuse shipped style/content. New indicators preserve adjacent layout; new designs need owner approval.
- All states at 1.15/1×/2×: `journey.shot(name)` in real Rust journeys. No temporary hooks/zoomed copies. Measure native pixels: `stilra_journey::frame`; [commands](../testing/journey.md#agent-quick-reference).
- Open exact artifact privately before handoff. Check full flow, alternatives/outcomes, real input, focus/dismissal, native and 2×; fix/recheck. Storyboard/clip/mockup; motion in playback/keyframes, full-output effects fullscreen, tall flows scrolled natively. Lead verifies owner's viewer.
- Handoff: approved revision, viewer/steps, simulated/source layers. Reproduce approved states before edits; resolve conflicts with author/lead. Compare same scale/content side by side, incl. overlays; measure deviations.
- Match shipped sidebar at same scale: label starts, row heights, group gaps, both trailing-action insets. Match dialog action rows; vary labels/width/selection, check hierarchy/insets/gaps/clipping and mixed/max readings.
