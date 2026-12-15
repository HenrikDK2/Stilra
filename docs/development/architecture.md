# Architecture

Stilra is a Rust Wayland desktop. The compositor owns windows, input and rendering; apps provide tools.

## Layout

| Directory | Ownership |
| --- | --- |
| `packages/` | Compositor and apps, grouped by component |
| `libs/` | Shared platform, protocol, UI and services |
| `tools/` | Development commands, benchmarks and launchers |
| `scripts/`, `nix/` | Wrappers, packaging and system integration |

`packages/wm/wm` connects clients/devices/services; `wm-*` crates separate its subsystems. Rendering uses Vulkan; Mesa lavapipe supports software rendering/tests. Locate owners with `just layout WORD` or the [source map](../reference/source-map.md).

## Contracts

Packages depend on their component and libraries; libraries use their own or lower layers; tools depend only on tools. The [crate check](../../tools/dev/src/checks/crates.rs) defines tiers and test exceptions.

Keep unsafe access in designated `sys*` wrappers and operator messages in `stilra-log`. Never copy code across components. Test overrides and virtual clocks require the existing test-switch feature. Keep test switches, overrides and virtual clocks out of shipped builds.

Reuse existing implementations. See [architectural decisions](../decisions/README.md) for durable rationale. Record reasons, verdicts and relevant comparisons in the [dependency register](../../scripts/checks/dependency-register.toml); `check-deps` checks lockfile agreement. Third-party crates require that own code is not and cannot be faster.

Store durable preferences in [configuration](../usage/configuration.md) or Home Manager; credentials and temporary state stay with their service.

## App API

[`stilra-app`](../../libs/facade/app/src/lib.rs) connects apps to Wayland, configuration and services:

| Need | API |
| --- | --- |
| Window / desktop surface | `App::window` / `App::layer` |
| Multiple surfaces | `Runtime`, `LayerViews` |
| Settings | `app.config` |
| Services | [D-Bus helpers](../../libs/facade/app/src/system_bus.rs) |

[`stilra-ui`](../../libs/toolkit/ui/src) owns widgets, layout, paint, input, focus, selection and transitions. Apps own state/actions; follow [design](design.md).
`SectionList::open_amount` synchronizes `TreeRow` disclosures with layout.
Pair `paint_checked_link` with `checked_link_height` for two-line destinations.
Use `ScrollWindow::with_height` for uniform rows in pixel viewports, including
partially visible rows. Use `ScrollDriver` for variable layouts. Share
`scroll::thumb` geometry between painting and dragging.
`NotificationCard::reply_with_focus` keeps the draft visible when focus moves
between the editor and actions.
Breadcrumbs expose their measured visible regions so app keyboard navigation
shares the same destinations and hit areas as pointer input, including truncation.
