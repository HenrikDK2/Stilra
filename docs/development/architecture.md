# Architecture

Stilra’s Wayland compositor owns windows, input and rendering.

## Layout

| Directory | Ownership |
| --- | --- |
| `packages/` | Compositor and apps, grouped by component |
| `libs/` | Shared platform, protocol, UI, services (`protocols`: XML) |
| `tools/` | Development commands, benchmarks and launchers |
| `tools/scripts/`, `nix/` | Thin wrappers over `stilra-dev`, packaging, system integration |

`packages/stilra-wm/main` connects clients, devices, services; `wm-*` crates split subsystems, session, flow-client. Rendering uses Vulkan; lavapipe covers software. Locate owners with `bin/peek find WORD` or [source map](../reference/source-map.md).

## Contracts

Packages depend on their component, libraries; libraries use their own or lower layers; tools depend only on tools. The [crate check](../../tools/dev/src/checks/crates.rs) defines tiers and test exceptions.

Confine unsafe to `sys*` wrappers. Use `stilra-log` for operators. Never copy code across components. Gate overrides and virtual clocks behind test switches; exclude from releases. Fuzz crates stay standalone ([hardening](hardening.md)). Development builds use one `dev` profile (opt-level 1 dependencies, macros 0, no ThinLTO), workspace feature unification, pinned nightly; releases and Nix use the stable pin ([checks](checks.md)).

Harnesses reuse `stilra-test`; journeys drive `journey-wm`. `stilra-trace`/`stilra-microbench`: benches. `stilra-sys`: identities, counters, `user_paths`, lazy SHM, idle-parked watchdog; `sys-{dmabuf,net,proc}`: rarities (lazy pixel pool).

Reuse implementations; record verdicts in [dependency register](../../tools/scripts/checks/baselines/dependency-register.toml); `check-deps` checks lockfile agreement. Third-party crates need proof own code cannot be faster. Profiles name packages.

Store preferences in [configuration](../usage/configuration.md) or Home Manager; credentials, temporary state stay with their service.

Local time uses the 64-bit TZif v2, v3 or v4 transition table and POSIX footer in `stilra-time`.

## App API

Use `MenuStack::size_in` with the available logical height and route wheel input to `scroll_at`. Keyboard navigation cancels submenu hover timers on all pages.

[`stilra-app`](../../libs/facade/app/src/lib.rs) · [Examples by task](app-recipes.md)

| Need | API |
| --- | --- |
| Window / desktop surface | `App::window` / `App::layer` |
| Multiple surfaces | `Runtime`, `LayerViews` |
| Reusable viewer | `ImageLoader`, `cancel` on close |
| Settings | `app.config` |
| Services | [D-Bus helpers](../../libs/facade/app/src/system_bus.rs) |

[`stilra-ui`](../../libs/toolkit/ui/src) owns widgets, layout, paint, input, focus, selection and transitions. Apps own state/actions; follow [design](design.md). [`stilra-ui-core`](../../libs/toolkit/ui-core/src) provides painting, text and input through `stilra-ui` re-exports. The compositor links only core.
`SectionList::open_amount` synchronizes `TreeRow` disclosures with layout.
Pair `paint_checked_link` with `checked_link_height` for two-line destinations.
`ScrollWindow::with_height` handles partial uniform rows. Use `ScrollDriver` for variable layouts. Share `scroll::thumb` geometry for painting and dragging.
`NotificationCard::reply_with_focus` preserves visible drafts across focus changes.
Breadcrumbs share measured keyboard and pointer targets after truncation.
`Icons::preload` and `Hold` cap icon waits at 100 ms.

Captures spill (`profile-capture-spill`). `PropertyRow` and `SettingsGroup::property` expose values. `CopyStatus` times `CopyFeedback` after `Clipboard::copy` submission. `Row::leading_insets` and `reserve_right` align columns. `Theme::positive()` and `Theme::error_text()` adapt colors. Panel services share `ServiceCard`.
