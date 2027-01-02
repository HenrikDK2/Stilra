# Architecture

Stilra’s Wayland compositor owns windows, input and rendering.

## Layout

| Directory | Ownership |
| --- | --- |
| `packages/` | Compositor and apps by component |
| `libs/` | Shared platform, protocol, UI, services (`protocols`: XML) |
| `tools/` | Development commands, benchmarks, launchers |
| `tools/scripts/`, `nix/` | Thin wrappers over `stilra-dev`, packaging, system integration |

`packages/stilra-wm/main` connects clients, devices, services: `handlers`/`backend` use the middle layers; those use `state` (`check-structure`). `wm-*` crates split subsystems, session, flow-client, journeys. Rendering uses Vulkan (`lavapipe` software; 10-bpc Gamma 2.2 `hdr_scene`). Owners: [source map](../reference/source-map.md).

## Contracts

Packages use their component and libraries. Library dependencies run laterally or downward. Tools use only tools. [Tiers and exceptions](../../tools/dev/src/checks/crates.rs).

Confine unsafe to `sys*` wrappers. `stilra-dbus` drops forged answers. Use `stilra-log` for operators. Never copy across components. Test switches exclude overrides, virtual clocks and mount fixtures from releases. Fuzz crates stay standalone ([hardening](hardening.md)). Development shares `dev` (dependencies 1, macros 0, no ThinLTO), unified features and pinned nightly. `stilra-host` inherits `dev`. Releases/Nix pin stable ([checks](checks.md)).

Harnesses reuse `stilra-test`; journeys drive `journey-wm`. `stilra-trace`/`stilra-microbench`/`stilra-fixtures`: benches. `stilra-sys`: `device_number`, identities, `CountingAlloc`, `user_paths`, lazy SHM (host pages), idle-parked watchdog; `sys-{dmabuf,net,proc}`: rarities (lazy pixel pool). `wm-gpu-frame` refills SHM idle-eviction lists in place.

Synchronize each DMA-BUF backing. `stilra-time` handles year-crossing transitions.

Reuse implementations. Compare JSON integers exactly. Record [dependency verdicts](../../tools/scripts/checks/baselines/dependency-register.toml). `check-deps` verifies lockfile agreement. Prove local code cannot outperform third-party crates. Profiles name packages.

Preferences: [configuration](../usage/configuration.md) or Home Manager; credentials, temporary state stay with their service.

## App API

Pair `MenuStack::size_in` with `scroll_at`.

[`stilra-app`](../../libs/facade/app/src/lib.rs) · [Examples by task](app-recipes.md)

| Need | API |
| --- | --- |
| Window / desktop surface | `App::window` / `App::layer` |
| Multiple surfaces | `Runtime`, `LayerViews` |
| Reusable viewer | [`ImageLoader`](../../libs/facade/app/src/image_view/tests.rs), [`cancel`](../../libs/facade/app/src/image_view/prefetch/tests.rs) on close |
| Settings | `Runtime::watch_config` |
| Services | [D-Bus helpers](../../libs/facade/app/runtime/src/system_bus.rs) |

[`stilra-ui`](../../libs/toolkit/ui/src) owns widgets, layout, paint, input, focus, selection and transitions. Apps own [state/actions](design.md). [`stilra-ui-core`](../../libs/toolkit/ui-core/src) provides painting, text and input via `stilra-ui` re-exports.
`SectionList::open_amount` synchronizes `TreeRow` disclosures with layout.
Pair `paint_checked_link` with `checked_link_height` for two-line destinations.
`ScrollWindow::with_height` handles partial uniform rows. `ScrollDriver` handles variable layouts. Share `scroll::thumb` for painting and dragging.
`NotificationCard::reply_with_focus` preserves drafts across focus changes.
Use keycodes from `stilra-input`. Filter untrusted names with `stilra_announce`.
`Icons::preload` and `Hold` cap icon waits at 100 ms. Misses persist once.

Captures spill (`profile-capture-spill`). `PropertyRow` and `SettingsGroup::property` expose values. `CopyStatus` times `CopyFeedback` after `Clipboard::copy`. `Row::leading_insets` and `reserve_right` align columns. `Theme::positive()` and `Theme::error_text()` adapt colors. Panel services share `ServiceCard`.
