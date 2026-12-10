# Architecture

## Layout
- Find entry points with `just layout <word>...` or [layout 1](architecture-layout-1.md), [layout 2](architecture-layout-2.md), [layout 3](architecture-layout-3.md) and [layout 4](architecture-layout-4.md).

## Ownership
- Keep policy in `packages/`, shared mechanisms in `libs/<layer>/<part>/` and kernel calls in `libs/platform/sys*` behind safe APIs. Components communicate through protocols/D-Bus.
- Libs depend only on their own layer or a lower one: platform < support < protocol < toolkit < services < facade (packages sit in facade). `stilra-dev check-crates` (tools/dev/src/checks/crates.rs) enforces it; its exception lists need a reason per edge.
- `wm-core` owns the pure WM model; `wm` owns I/O, protocols, devices, surfaces, rendering and capture. Share scene geometry across renderers.
- Code split out of `wm` lives in its own crate below it (`wm-output`: output list, scale, surface resampling; `wm-effects`: blur grid, blur regions, paint order, backdrop damage history; `wm-gpu`: the Vulkan renderer core, which wm's `render::gpu::Renderer` wraps with scene caches and State glue; `wm-kms`: KMS plan and options, plane planner and model, scanout requests, retry and device caps, flip timing, color persistence, wm's `backend::kms` keeps device, frame and State glue; `wm-capture`: capture targets over plain client-buffer views, damage, row copies, downscale, exclusion overlays, share rings, frame objects and trace rows, wm's `capture` keeps sessions, streams, policy, pacing and State glue; `wm-session`: session program spawn, respawn, reap and environment, wm's `session` keeps idle, lock, greeter, autostart and State glue; `wm-profile-probe`: State-free profiler probes; `wm-input`: seat state, key routing and delivery, layouts, touch, pointer space, cursor themes; `wm-xwayland`: Xwayland server and X11 WM; shared data such as trace events, `Damage` and output pixels in `wm-core`) and takes narrow context structs built from the root's fields, never `&mut State`; where it must drive compositor policy (layout, focus, clipboard) it calls a host trait the root implements (`XwmHost`). `COMPONENT_TIERS` in `tools/dev/src/checks/crates.rs` orders these crates and rejects edges back up.
- Vulkan keeps one copy of a textured surface's pixels: commits into an existing texture copy SHM damage straight into upload staging (`Surface::lazy`, `state/lazy.rs`, `vk/commit_copy.rs`) and `Surface::pixels` stays empty. Readers that need pixels (capture, close ghosts, effects/HDR/banners, non-SHM commits) call `State::materialize_pixels`, which reads the texture back. Device loss repaints from the next client commit; software composition never goes lazy. Where `/dev/udmabuf` opens and the startup self-test passes, a lazy commit copies nothing: the surface holds the `wl_buffer` and the frame copies its damage on the GPU from the client's pages (`render/gpu/shm_holds.rs`; limits and refusals in `stilra_sys::shm_dmabuf`); every refusal copies that buffer as before, `STILRA_SHM_IMPORT=0` all of them.
- Portal owns grants and capture delivery; panel owns rail and service UI; Files owns navigation and operations. Reuse shared toolkit and facade APIs.
- End-to-end journey cases are Rust tests in `<package>/tests/journey_*.rs` (`libs/support/journey`) plus real-session cases in `libs/support/journey-boot`; fixtures stay with packages.

## Diagnostics
- `stilra-log` (`stilra_log::warn!` etc.) is the only operator-facing channel; non-CLI code never calls `println!`/`eprintln!`. Platform crates sit below it and return errors instead.
- `wm_core::trace` / `stilra_trace::Trace` records state changes for journeys and `--trace`; it is not a log: a failure goes to `stilra-log` too.
- `stilra_trace::profile` probes (`app::profiling`) time spans while recording; free when off. Dumps (`--dump`, `stilra report`, `--kms-plan`) are on-demand text for bug reports.
- Stdout/stderr marker lines (`panel-frame-ready`, `icon-step`, `fake KMS …`) exist only behind measure or test switches as the protocol with journeys; keep their text stable.
- Errors: `io::Result` at I/O edges, a small typed enum implementing `Error` where callers match, `String` only for CLI arguments; no `Box<dyn Error>` in `libs/facade/app` or `files`.

## Docs
- [Index](../README.md), [Behavior](../behavior/behavior.md), [coding](coding-guidance.md), [performance](../performance/performance.md), [design](design-language.md), [client API](app-api.md).
- [Journeys](../testing/journey.md), [hardware](../testing/hardware-test.md), [profiling](../performance/profiling.md), [trace](../performance/trace.md), [Nix](../nix/nix.md), [usage profile](../performance/usage-profile.md).
