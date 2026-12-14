# Design language

Shared components establish appearance and interaction; apps supply content and policy. The contract covers nested controls, all interaction states, narrow/wide layouts and 1×/1.15×/2× scale. [Widget API](app-api.md#shared-widgets).

## Principles

### Core principles

- **Component reuse**: `stilra-ui` owns layout, hit testing, styling, focus, selection and transitions; `stilra-app` supplies wiring; apps supply data/actions/state. Capabilities belong to shared widgets, without local copies or theme overrides that recreate states.
- **Progressive disclosure**: the main action appears first on open/reopen; peer choices stay together; details are explicit; selection survives close.
- **Frosted surfaces**: every translucent backdrop blurs; blur/tint/border/shadow/animated clip share one contour; foreground stays crisp.
- **Design tokens**: configured colors/radii/spacing/type, with orange as the default accent; fixture colors remain test-only.
- **Layout stability**: order/size/position settle before paint; late data has reserved space; bounded loads retain old content. Only user sort/reload reorders content. New indicators preserve adjacent layout.
- **Grid alignment / Gestalt continuity**: headers/cells, popovers/triggers and menus/grids align; the trigger-to-popover path stays clear.
- **Local consistency**: nearby weight/baseline/groups/feedback match. Pickers reuse Files navigation/thumbnails/selection, omitting browsing-only disk/item counts.
- **8-point spacing system**: symmetric 4/8 px spacing, consistent icon/divider gaps, square chevrons, ≥24 px label/shortcut gap. Readings sit closer to their own icons; full values/units fit, including 100% battery; insets balance.
- **Shared gutters**: visible left/right edges of stacked cards, toolbars and panels align.
- **Stacked content**: inter-element gaps and group padding stay balanced; containers expand on wrap/growth. Gutters/gaps remain consistent at narrow/wide sizes, fractional scales and selected states.
- **Visual hierarchy / restraint**: few accents, light surfaces, equal peer primary-button height/weight; floating tools hug rows; no stacked outlined settings buttons.
- **Typography**: regular Inter, no substitutes/heavy bold; physical-pixel baselines.
- **Iconography**: shared task-grouped vectors, accessible names, hover/keyboard labels, usable targets.
- **Affordance and signifiers**: recognizable rest/selected states, balanced icon/label spacing and chevrons pointing toward opening.
- **Pointer feedback**: hand for buttons, I-beam for text, resize arrows. Divider cursor persists through drag, resolves on release; disabled controls are inert.
- **Interaction states**: rest/hover/press/release/focus/selection/disabled states ease between each other; press is visible; late content fades without reflow.
- **Motion by default**: short, smooth view/menu/selection/live-update transitions remain smooth under load. Input responds immediately and redirects motion without jumps. Reduced motion is respected; no frames run at rest.
- **Hit targets**: control plus padding; subtle divider with wider hover/drag area and stronger feedback; resizing preserves sort.
- **Gesture cancellation**: release outside cancels activation; drag suppresses click; pressed state clears on end/interruption.
- **Selection and focus**: accessible choice and distinct hover/focus/selection; status icons represent only independent capabilities/readings.
- **Outlines and pixel snapping**: shared edge colors/strokes; table dividers meet without gaps/doubles, including 1.15×.
- **Keyboard navigation**: every action is reachable in reading order, focus stays visible and dismissal restores opener focus.
- **Accessible feedback**: color plus shape/icon/text; contrast on light/dark/textured/translucent backdrops.
- **Responsive layout**: long labels, larger text and narrow windows fit through wrapping related controls, scrolling and revealing cut text.
- **Task states and recovery**: distinct loading/empty/error states; recovery beside content, preserving input.
- **Destructive actions**: action and target are named, undo is preferred and irreversible confirmation starts with safe focus.

### Popovers and dialogs

- **Popover composition**: same controls alone/embedded; continuous background and matching group gaps. Shared status surfaces; distinct urgent/destructive states.
- **Context menus**: Files' shared layout/paint/interaction, with matching divider weight, group gaps, icon/label alignment and states across apps at equal scale.
- **Dialog action rows**: selector label/chevron/minimum target/insets fit the row. Trailing actions contain secondary Cancel and a primary Select File/Select Files/Open/Save/Save here according to intent. Labels stay stable; destination picking is direct.
- **Tooltips**: dashboard popover surface/radius/padding/type; useful information only, none for idle empty items.
- **Motion and continuity**: popovers stay anchored to the active opener with a clear gap; reversal starts from the current state; edges and reduced motion preserve the anchor.

### Lists, tables and settings

- **Sidebar rhythm**: quiet disclosure headers, aligned labels, one icon/chevron column, consistent row heights/open/closed gaps and both trailing-action insets; hover never changes geometry.
- **List-row settings pattern**: labels left, actions beside items, frequent controls inline; no single-choice selectors/redundant headings.
- **Table alignment**: left-aligned headers, including numeric, have consistent insets; sort arrows follow labels; values sit beneath. Row alignment survives sorting/resizing.
- **Header focus**: outlines follow column dividers, not text; labels and sort arrows sit inside padding. Focused headers remain free of clipping/gaps/double strokes before/after resize at 1×/1.15×/2×.
- **Content-fit sizing**: related items stay grouped, with separate name/control/full-reading budgets; ellipsis has hover/keyboard reveal; no horizontal scroll or empty tips.
- **Status readings**: value/capability/activity remain distinct; compact/expanded readings agree; estimates come only from the service.

### Scroll behavior

- **Text at scroll boundaries**: headings/labels remain readable at both edges, with padding clear of pinned controls and no clipped glyphs at rest. This holds after wheel/Home/End/Page Up/Down/focus/resize at 1×/1.15×/2×.
- **Scroll feel**: `stilra_ui::scroll::Scroller` + `stilra_app::ScrollFeed` provide eased accelerating wheel, 1:1 touchpad+fling, hard clamp, keyboard/reveal glide and reduced-motion jumps. Integer `ScrollDriver`, fixed-row `ScrollWindow` and `Menu::set_frame`/`scroll_tick` share scroll math. The viewport clips; frames run only during animation (`SCROLL_FRAME_NS`/`Motion::keep`).
