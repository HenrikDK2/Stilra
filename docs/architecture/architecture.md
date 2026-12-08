# Architecture

## Layout
- Find entry points with `just layout <word>...` or [layout 1](architecture-layout-1.md), [layout 2](architecture-layout-2.md) and [layout 3](architecture-layout-3.md).

## Ownership
- Keep policy in `packages/`, shared mechanisms in `libs/<layer>/<part>/` and kernel calls in `libs/platform/sys` behind safe APIs. Components communicate through protocols/D-Bus.
- `wm-core` owns the pure WM model; `wm` owns I/O, protocols, devices, surfaces, rendering and capture. Share scene geometry across renderers.
- Portal owns grants and capture delivery; panel owns rail and service UI; Files owns navigation and operations. Reuse shared toolkit and facade APIs.
- End-to-end tests live in `scripts/journey/`; fixtures stay with packages.

## Docs
- [Index](../README.md), [Behavior](../behavior/behavior.md), [coding](coding-guidance.md), [performance](../performance/performance.md), [design](design-language.md), [client API](app-api.md).
- [Journeys](../testing/journey.md), [hardware](../testing/hardware-test.md), [profiling](../performance/profiling.md), [trace](../performance/trace.md), [Nix](../nix/nix.md), [usage profile](../performance/usage-profile.md).
