# Shell client API

[stilra-app](../../libs/facade/app/src/lib.rs): apps own policy; reuse shared role/service/widget APIs.

- `App`: single roles. `Runtime::new(source)?`: protocol queues, multiple outputs. `app.config::<Settings, _>(path)?`: load/watch typed config.
- Typed D-Bus models: `state`, `command`, `on_event` via shared runtime. `LayerViews`/`layer_views!` own output roles; `ViewFrame::paint` keeps per-slot damage history.

## Shared widgets

Reuse themed controls in [`libs/toolkit/ui`](../../libs/toolkit/ui):
- Actions: `Button`, `Toggle`, `Slider`, `Tab`, `Segmented`.
- Navigation/choice: `Row`, `Menu`, `MenuItem`, `Breadcrumb`, `SectionList`, `ListView`, `GridView`.
- Text/dialogs: `TextEdit`, `PasswordField`, `Modal`, `ConfirmDialog`.
- Feedback: `Tooltip`, `Indicator`, `OperationProgress`, `drag_icon`, `drop_highlight`.
