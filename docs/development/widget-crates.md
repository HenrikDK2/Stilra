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
