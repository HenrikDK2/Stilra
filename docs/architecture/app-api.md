# Shell client API

Apps own model/policy; [`stilra-app`](../../libs/facade/app/src/lib.rs) supplies the runtime and surface wiring.

| Step | API |
| --- | --- |
| Create a surface | `App::window` / `App::layer` for one role; `Runtime::new(source)?` for shared protocol queues and multiple surfaces |
| Load preferences | `app.config::<Settings, _>(path)?` creates defaults, validates and watches atomic replacements |
| Connect services | Typed D-Bus `state`, `command`, `on_event` through the [shared bus](../../libs/facade/app/src/system_bus.rs) |
| Paint each output | `LayerViews` / `layer_views!` own roles, scale and pacing; `ViewFrame::paint` preserves per-slot damage history |

Shared view state/layout/paint belongs in `stilra-ui`; apps supply data, decode/input adapters and actions. [Design contract](design-language.md).

## Shared widgets

[`stilra-ui`](../../libs/toolkit/ui/src) provides themed controls:

| Purpose | Types |
| --- | --- |
| Actions | `Button`, `Toggle`, `Slider`, `Tab`, `Segmented` |
| Navigation/choice | `Row`, `Menu`, `MenuItem`, `Breadcrumb`, `SectionList`, `ListView`, `GridView` |
| Text/dialogs | `TextEdit`, `TextField` (`password(true)` for masking), `Modal`, `ConfirmDialog` |
| Feedback | `Tooltip`, `Indicator`, `OperationProgress`, `drag_icon`, `drop_highlight` |
