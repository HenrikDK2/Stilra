# Shell client API

See [stilra-app](../../libs/facade/app/src/lib.rs) for available features. Apps own policy and use shared role, service and widget APIs.

The current facade offers two entry points. Single-role clients use `App`, as in calibrate. Clients with a protocol queue and several outputs use `Runtime::new(source)?`, as in wallpaper. The runtime owns the poll. Use `runtime.after(delay, callback)?` for a resettable or cancellable deadline, `watch_directories` for directory changes and `run_with_idle` for one idle job per readiness check. The worker helper delivers results in order.

With the config feature, `app.config::<Settings, _>(path)?` creates the default file, loads the initial snapshot and watches replacements. Declare a flat typed file with `config_schema!(Settings { muted: bool = "false" } in Model => settings);` or implement `Config` and `ConfigModel` for a custom format. Invalid edits keep the previous state.

With the `dbus` feature, `let network = Network::connect(&runtime)?;` attaches a typed model to its shared bus. The handle exposes `state`, `command` and `on_event`. Models follow their service owners and are rebuilt when a lost bus returns. For other sources, `runtime.attach(adapter, on_event)?` returns a typed handle. The adapter implements `EventService`, supplies one stable key per open file description, and publishes readable, writable and priority interest. The runner refreshes registrations after commands and readiness.

Wallpaper uses `LayerViews` and `layer_views!` for output role lifecycle. `ViewFrame::paint` acquires an available slot and presents the callback's damage. Each slot retains its own history. Wallpaper chooses the transition and prefetch deadline. The optional slideshow feature in stilra-image owns transition rendering and damage calculation. Use `LockViews` and `lock_views!` for session lock surfaces.
