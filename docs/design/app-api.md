# Shell client API

See [stilra-app](../../libs/facade/app/src/lib.rs) for available features. Apps own policy and use shared role, service and widget APIs.

The current facade offers two entry points. Single-role clients use `App`, as in calibrate. Clients with a protocol queue and several outputs use `Runtime::new(source)?`, as in wallpaper. The runtime owns the poll. Use `runtime.after(delay, callback)?` for a resettable or cancellable deadline, `watch_directories` for directory changes and `run_with_idle` for one idle job per readiness check. The worker helper delivers results in order.

With the config feature, `app.config::<Settings, _>(path)?` creates the default file, loads the initial snapshot and watches replacements. Declare a flat typed file with `config_schema!(Settings { muted: bool = "false" } in Model => settings);` or implement `Config` and `ConfigModel` for a custom format. Invalid edits keep the previous state.

With the `dbus` feature, `let network = Network::connect(&runtime)?;` attaches a typed model to its shared bus. The handle exposes `state`, `command` and `on_event`. Models follow their service owners and are rebuilt when a lost bus returns. For other sources, `runtime.attach(adapter, on_event)?` returns a typed handle. The adapter implements `EventService`, supplies one stable key per open file description, and publishes readable, writable and priority interest. The runner refreshes registrations after commands and readiness.

Wallpaper uses `LayerViews` and `layer_views!` for output role lifecycle. `ViewFrame::paint` acquires an available slot and presents the callback's damage. Each slot retains its own history. Wallpaper chooses the transition and prefetch deadline. The optional slideshow feature in stilra-image owns transition rendering and damage calculation. Use `LockViews` and `lock_views!` for session lock surfaces.

## Shared widgets

Every GUI control comes from [`libs/toolkit/ui`](../../libs/toolkit/ui). Apps compose the shared themed widgets and define their actions.

- `Button`, `IconButton` and `ButtonStrip` show rounded label or icon actions, with an accent fill for primary buttons and a focus outline.
- `Toggle` has a pill track and round thumb. `Slider` fills a horizontal track from the left and can show a round knob.
- `Tab` highlights the active label with a soft pill. `Segmented` puts equal-width choices side by side and highlights the selected segment.
- `Row` highlights the active or focused row. `Row::choice` adds a check beside the active option. `Menu` stacks `MenuItem` rows with command labels, submenu chevrons, switches or sliders. Tray menus show checked or empty square markers in command rows.
- `TextEdit` paints an inset field with a caret and selection. `PasswordField` masks the answer with dots. `SuffixField` puts a fixed suffix beside the editable text.
- `DialogCard` is a rounded themed panel. `ConfirmDialog` sizes its Frost card to the content up to 420 logical pixels, wraps the message, and places Cancel then the primary action at the trailing edge. Destructive buttons use the shared neutral fill with `#ff8c90` text. `option_row` shows a title above a detail, with an outline on the selected row.
- `Breadcrumb` separates path segments with chevrons. `SectionList` groups rows under captions. `ListView` supports ruled rows and column headings. `GridView` groups each icon or preview with its filename in one rounded tile.
- `Tooltip` is a compact rounded bubble with a title and optional detail. `Indicator` shows a caption with an optional icon or level bar. `OperationProgress` pairs a task label and progress track with an action. `progress_bar` fills a track with accent color. `capacity_bar` shows used space in a track, and `capacity_outline` adds a border.
- `drag_icon` shows a floating icon or stack with an item count and action badge. `drop_highlight` draws a rounded focus outline around the destination.
