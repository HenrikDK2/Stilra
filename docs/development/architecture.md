# Architecture

Stilra’s Wayland compositor owns windows, input and rendering.

## Layout

| Directory | Ownership |
| --- | --- |
| `packages/` | Compositor and apps, grouped by component |
| `libs/` | Shared platform, protocol, UI and services |
| `tools/` | Development commands, benchmarks and launchers |
| `tools/scripts/`, `nix/`, `.claude/hooks/` | Wrappers, packaging, system integration, agent hooks |

`packages/stilra-wm/main` connects clients/devices/services; `wm-*` crates separate its subsystems. Rendering uses Vulkan; Mesa lavapipe supports software rendering/tests. `libs/support/score` owns the performance score areas, weights and ranking. Locate owners with `just layout WORD` or the [source map](../reference/source-map.md).

## Contracts

Packages depend on their component and libraries; libraries use their own or lower layers; tools depend only on tools. The [crate check](../../tools/dev/src/checks/crates.rs) defines tiers and test exceptions.

Confine unsafe access to designated `sys*` wrappers. Use `stilra-log` for operators. Never copy code across components. Gate overrides and virtual clocks behind test switches. Exclude all three from shipped builds.

Test harnesses reuse `stilra-test` for child ownership and `stilra-sys` for stable process identities. Lock screen uses `stilra-sys`.

Reuse implementations. Record reasons and verdicts in the [dependency register](../../tools/scripts/checks/baselines/dependency-register.toml); `check-deps` checks lockfile agreement. Third-party crates require that own code cannot be faster. Profiles name packages.

Store preferences in [configuration](../usage/configuration.md) or Home Manager; credentials and temporary state stay with their service.

## App API

[`stilra-app`](../../libs/facade/app/src/lib.rs) · [Examples by task](app-recipes.md)

| Need | API |
| --- | --- |
| Window / desktop surface | `App::window` / `App::layer` |
| Multiple surfaces | `Runtime`, `LayerViews` |
| Settings | `app.config` |
| Services | [D-Bus helpers](../../libs/facade/app/src/system_bus.rs) |

[`stilra-ui`](../../libs/toolkit/ui/src) owns widgets, layout, paint, input, focus, selection and transitions. Apps own state/actions; follow [design](design.md).
`SectionList::open_amount` synchronizes `TreeRow` disclosures with layout.
Pair `paint_checked_link` with `checked_link_height` for two-line destinations.
`ScrollWindow::with_height` handles partial uniform rows. Use `ScrollDriver` for variable layouts. Share `scroll::thumb` geometry for painting and dragging.
`NotificationCard::reply_with_focus` preserves visible drafts across focus changes.
Breadcrumbs share measured keyboard and pointer targets after truncation.
`Icons::preload` and `Hold` cap first-frame theme icon waits at 100 ms.

`PropertyRow` and `SettingsGroup::property` expose nonsecret values. `CopyStatus` times `CopyFeedback` after `Clipboard::copy` submission. `Row::leading_insets` and `reserve_right` align columns. `Theme::positive()` and `Theme::error_text()` adapt colors. Panel services share `ServiceCard`.
