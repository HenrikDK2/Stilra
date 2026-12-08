# Shell client API

See [stilra-app](../../libs/facade/app/src/lib.rs). Apps own policy and reuse shared role, service and widget APIs.

- `App` handles single roles; `Runtime::new(source)?` handles protocol queues and multiple outputs. `app.config::<Settings, _>(path)?` loads and watches typed config.
- Typed D-Bus models expose `state`, `command` and `on_event` through the shared runtime. `LayerViews`/`layer_views!` own output roles; `ViewFrame::paint` preserves slot-specific damage history.

## Shared widgets

Reuse themed controls in [`libs/toolkit/ui`](../../libs/toolkit/ui):
- Actions: `Button`, `ButtonStrip`, `Toggle`, `Slider`, `Tab`, `Segmented`.
- Navigation and choice: `Row`, `Menu`, `MenuItem`, `Breadcrumb`, `SectionList`, `ListView`, `GridView`.
- Text and dialogs: `TextEdit`, `PasswordField`, `SuffixField`, `DialogCard`, `ConfirmDialog`.
- Feedback: `Tooltip`, `Indicator`, `OperationProgress`, `drag_icon`, `drop_highlight`.
