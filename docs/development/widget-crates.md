# Choosing UI and desktop dependencies

Existing application imports continue to work. A library using just one
part of a facade can depend on its owner directly. These examples use
ordinary static Rust types, so passing a value back to the facade needs
no conversion.

| Existing path | Direct path |
| --- | --- |
| `stilra_image::Image` | `stilra_image_api::Image` |
| `stilra_wlclient::Size` | `stilra_wlclient_transport::Size` |
| `stilra_ui::Rect` | `stilra_ui_core_paint::Rect` |
| `stilra_icons::Desktop` | `stilra_icons_api::Desktop` |
| `stilra_desktop::Applications` | `stilra_desktop_entries::Applications` |
| `stilra_app::Lane` | `stilra_app_runtime::Lane` |

A capture buffer can supply decoded pixels without linking decoders.

```rust
use stilra_image_api::Image;
let pixel = Image { width: 1, height: 1, pixels: vec![0xff112233] };
```

A client can measure a buffer without linking input dispatch.

```rust
use stilra_wlclient_transport::Size;
assert_eq!(Size::new(4, 8).area(), 32);
```

A layout can calculate paint bounds independently of menus and dialogs.

```rust
use stilra_ui_core_paint::Rect;
assert_eq!(Rect::new(3, 5, 8, 6).right(), 11);
```

See [crate boundaries](thin-crates.md) for graph checks.

## What to depend on

- **Pixels**. Use `stilra-image-api` for storage and placement, `-encode` for
  PNG output, `-render` for resampling, `-decode` for readers, `-thumbnail`
  for tiles and `-wallpaper` for playback or publication. Request
  `thumbnail-cache`, `svg` and `slideshow` on their respective owners.
- **Widgets**. Software rendering lives in `stilra-ui-core-paint`. Editing
  and interaction live in `stilra-ui-core`. The control, dialog, list and
  preview libraries export their own `widgets` modules. Use `stilra-ui` for
  menus, grid and list views or a combination of widget families.
  `Brush::paragraph` takes logical bounds and returns logical height.
  `Text::draw_wrapped` takes `(area, max_lines)` and returns the height of the
  lines painted. Both the area and the returned height are in buffer pixels.
- **Application loops**. Use `stilra-app-runtime` for worker queues,
  `stilra-app-artwork` for file previews, and `stilra-app-surfaces` for
  Wayland surface management. `stilra-app` provides overlays and shell clients.
- **Desktop services**. Use `stilra-desktop-launch` for executable lookup,
  `-entries` for MIME handlers and launch actions, `-search` for indexes
  and `-picker` for chooser requests. For icons, `stilra-icons-pixels`
  handles pixel sources. `stilra-icons-themes` owns the deferred theme cache.
