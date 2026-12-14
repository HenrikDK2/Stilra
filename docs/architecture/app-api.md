# Desktop app API

Desktop apps own their data and actions. [`stilra-app`](../../libs/facade/app/src/lib.rs) connects them to Wayland, configuration and system services.

| Need | Start here |
| --- | --- |
| A window or desktop surface | `App::window` or `App::layer` |
| Several surfaces | `Runtime` and `LayerViews` |
| Saved settings | `app.config` |
| System services | [Shared D-Bus helpers](../../libs/facade/app/src/system_bus.rs) |

## Shared widgets

Use [`stilra-ui`](../../libs/toolkit/ui/src) for buttons, menus, lists, grids, text fields, dialogs and progress indicators. Keep reusable layout, painting and input handling there so improvements reach every app.

An existing app in [`packages/`](../../packages/) is the best starting example. Follow the [design language](design-language.md) for appearance and interaction, and the [component boundaries](component-boundaries.md) when adding shared code.
