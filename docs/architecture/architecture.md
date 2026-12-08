# Architecture

## Layout
- Find entry points with `just layout <word>...` or [layout 1](architecture-layout-1.md), [layout 2](architecture-layout-2.md) and [layout 3](architecture-layout-3.md).

## Ownership
- Keep policy in `packages/`, shared mechanisms in `libs/<layer>/<part>/` and kernel calls in `libs/platform/sys` behind safe APIs. Components communicate through protocols/D-Bus.
- `wm-core` owns the pure WM model; `wm` owns I/O, protocols, devices, surfaces, rendering and capture. Share scene geometry across renderers.
- Vulkan keeps one copy of a textured surface's pixels: commits into an existing texture copy SHM damage straight into upload staging (`Surface::lazy`, `state/lazy.rs`, `vk/commit_copy.rs`) and `Surface::pixels` stays empty. Readers that need pixels (capture, close ghosts, effects/HDR/banners, non-SHM commits) call `State::materialize_pixels`, which reads the texture back. Device loss repaints from the next client commit; software composition never goes lazy.
- Portal owns grants and capture delivery; panel owns rail and service UI; Files owns navigation and operations. Reuse shared toolkit and facade APIs.
- End-to-end tests live in `scripts/journey/`; fixtures stay with packages.

## Docs
- [Behavior](../behavior/behavior.md), [coding](coding-guidance.md), [performance](../performance/performance.md), [design](design-language.md), [client API](app-api.md).
- [Journeys](../testing/journey.md), [hardware](../testing/hardware-test.md), [profiling](../performance/profiling.md), [trace](../performance/trace.md), [Nix](../nix/nix.md), [benchmarks](../benchmarks/README.md).
- Research: [reuse](../research/2026-12-07-whole-de-reuse-audit.md), [pointer](../research/2026-12-07-pointer-feedback.md), [security](../research/2026-12-07-desktop-security.md), [optimization](../research/2026-12-08-advanced-optimisation.md), [performance audit](../research/2026-12-08-performance-audit.md), [profiler](../research/2026-12-07-profiler-gap-audit.md), [widgets](../research/widget-inventory.md).
- Decisions: [dependencies](../decisions/0001-dependency-policy.md), [sharing](../decisions/0004-screen-sharing.md), [Files workers](../decisions/0005-files-worker-lanes.md).
