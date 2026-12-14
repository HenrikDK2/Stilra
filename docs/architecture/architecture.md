# Architecture

Stilra is a Rust Wayland desktop. The compositor manages windows, input and rendering; separate apps provide the panel, launcher, file manager and other desktop tools.

## Layout

| Directory | What belongs here |
| --- | --- |
| `packages/` | Compositor and desktop apps, grouped by component |
| `libs/` | Shared platform, protocol, UI and service code |
| `tools/` | Development commands, benchmarks and launchers |
| `scripts/`, `nix/` | Command wrappers, packaging and system integration |

Start in the component you want to change. Reusable behavior belongs in a shared library; app-specific decisions stay with the app. The [component boundaries](component-boundaries.md) explain the checks that enforce this.

## Wm notes

`packages/wm/wm` connects Wayland clients, devices and desktop services. Smaller `wm-*` crates handle layout, input, rendering, capture and session support. Rendering uses Vulkan, with Mesa lavapipe available for software rendering and tests.

## Desktop apps

Apps use the [shared client API](app-api.md) and [design language](design-language.md) for consistent controls, focus, spacing and motion.

## Find your way around

Use the [development guide](../development/dev-shell.md) to build and check a change. For deeper investigation, see the [profiler](profiler.md) and [known limitations](limitations.md).

Detailed source maps support `just layout WORD`: [packages](architecture-layout-1.md), [platform and toolkit](architecture-layout-2.md), [services and tools](architecture-layout-3.md), and [integration](architecture-layout-4.md).
