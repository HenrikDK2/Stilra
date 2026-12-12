# Architecture

## Layout
- Owners: `just layout <word>...`; source/callers: `scripts/dev/ctx find`/`ctx impact`. Maps: [1 packages](architecture-layout-1.md), [2 platform/protocol/toolkit/desktop](architecture-layout-2.md), [3 services/facade/support/tools](architecture-layout-3.md), [4 scripts/Nix/docs](architecture-layout-4.md).
- `packages/<component>/<crate>` owns product policy; `libs/<layer>/<crate>` owns shared mechanisms. Tools: `tools/dev`, `tools/bench`, `tools/tables` (layout 3); `just tables` runs stilra-tables.
- Root: docs, libs, nix, packages, scripts, tools, tool config dirs; README.md, LICENSE.md, AGENTS.md, Cargo/Nix manifests/locks, tool discovery files (`check-guards`). [Handoff](../workflow/handoff.md); scratch/evidence: `.target/`.
- Lib layers (lowest first): platform (OS/hardware/pure models), support (logs, trace, test helpers), protocol (wire clients), toolkit (visual primitives/widgets), services (config/service mirrors), facade (app/lock-screen; packages count as facade).
- Five sys crates (roles in layout 2): sys, sys-display, sys-profiling, sys-pixels, sys-vulkan. Only sys and sys-pixels are leaves; others use sys.
- Wm tiers: layout 1, `COMPONENT_TIERS`. `wm` is composition root; wm-portal, wm-wallpaper, wm-bench, stilra-profile are separate binaries.

## Conventions
| Rule | Why | Enforced by |
| --- | --- | --- |
| Libs depend on own/lower layer (platform < support < protocol < toolkit < services < facade); components on own crates/libs; tools on no workspace crate | avoid cycles/rebuilds | `check-crates` (`LAYERS`, `COMPONENTS`; reason per exception) |
| Extracted wm-* depend only on lower tiers, never wm | no access to State | `check-crates` (`COMPONENT_TIERS`) |
| Crate target 25000 source lines; review growth, split by ownership, not size alone | reviewable compile units | `check-guards` advice, `scripts/checks/crate-size-caps` |
| File ≤300 code lines; function ≤100; complexity 25, nesting 6, arguments 6 | focused code units | `check-lines`, `line-limit-exempt`, clippy (`Cargo.toml`, `.cargo/clippy.toml`) |
| Unsafe only in five sys* crates behind safe wrappers; no `#![allow(unsafe_code)]` elsewhere; fixed `SYS_EDGES` | clear audit boundary, fewer sys builds | workspace `unsafe_code = "deny"`, `check-crates` (`UNSAFE_CRATES`, `UNSAFE_FILES`) |
| State-free policy; wm implements `XwmHost` for focus/layout/clipboard. Field context structs are lighter but incomplete | isolated/testable policy | `COMPONENT_TIERS`, review |
| `io::Result` at I/O; small typed Error where matched; String only CLI args; no `Box<dyn Error>` in libs/facade/app or files, no new public `Result<_, String>` | match failure kinds | `check-guards`, `scripts/checks/error-result-baseline` |
| Operator messages only via stilra-log; no non-CLI println!/eprintln!; platform returns errors (existing below-log eprintln accepted); gate test/measure markers | centralized logs, journey marker protocol | review, `check-test-switches` |
| Bind Unix sockets via `stilra_os::private_socket` (private dir, owner-only mode, one framing) | private sockets, same framing | `check-guards` (named exceptions) |
| Virtual test clock only; WM_TEST_* and fixtures compile only with test-switches | no sleep/flakes or release switches | `check-vclock` (`vclock-time-allowlist`), `check-test-switches --release` |
| Vulkan only: GPU then lavapipe, otherwise fatal naming VK_ADD_DRIVER_FILES; Nix tests lavapipe | one path for effects/HDR/capture, no hidden driver failure | construction; [backends](../behavior/behavior-backends.md#renderer-selection-and-recovery) |
| No visual/recorded evidence in git (images, frame dumps, .trace, profile bundles, plans) | avoid stale evidence/bloated history | `check-guards` allowlist; commits and `<target>/journey-shots/` |
| Register third-party crates ([approval and evidence rules](dependencies.md)) | retain own code if faster/can be faster | `check-deps` |

Explain named exceptions in `scripts/checks/` or `tools/dev/src/checks/`. Enforced caps/baselines only shrink; crate size targets may change with rationale.

## Wm notes
- wm-gpu: renderer core; wm-kms/wm-capture/wm-session: State-free cores. wm owns devices/streams/glue and scene caches (`render::gpu::Renderer`). Capture fd resolver: function pointer, not generic.
- One client pixel copy: upload SHM damage to existing texture via staging (`Surface::lazy`, `state/lazy.rs`, `libs/platform/sys-vulkan/src/vk/commit_copy.rs`); `Surface::pixels` empty. Capture/close ghosts/effects/HDR/banners/non-SHM readers use `State::materialize_pixels` readback. Device loss repaints from next commit.
- With usable /dev/udmabuf and passing startup self-test, lazy commit holds wl_buffer; GPU copies damage from client pages at frame (`render/gpu/shm_holds.rs`; limits/refusals: `stilra_sys::shm_dmabuf`). Refusal copies that buffer normally; STILRA_SHM_IMPORT=0 forces all copies.
- Portal: grants/delivery; panel: rail/services; Files: navigation/ops. Reuse toolkit/facade. Shared view state/layout/paint in stilra-ui; app owns decode/input adaptors (image view).

## Diagnostics
- Operator logs: `stilra_log::warn!` etc. ([conventions](#conventions)). `stilra report` (Mod+Shift+F11; `--crash` after wm crash): session logs/facts zip, no app logs or secret-bearing files.
- `wm_core::trace`/`stilra_trace::Trace`: state changes for journeys/`--trace`, not logs; also log failures.
- `stilra_trace::profile` probes (`app::profiling`): spans when recording, free when off. `--dump`, `stilra report`, `--kms-plan`: on-demand text.

## Docs
- [Index](../README.md), [Behavior](../behavior/behavior.md), [coding](coding-guidance.md), [dependencies](dependencies.md), [performance](../performance/performance.md), [design](design-language.md), [client API](app-api.md).
- [Journeys](../testing/journey.md), [test policy](../testing/policy.md), [hardware](../testing/hardware-test.md), [profiling](../performance/profiling.md), [trace](../performance/trace.md), [Nix](../nix/nix.md), [usage profile](../performance/usage-profile.md).
