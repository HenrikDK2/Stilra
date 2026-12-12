# Architecture

## Layout
- Find owners with `just layout <word>...`, callers/source with `scripts/dev/ctx find`/`ctx impact`. Detailed maps: [layout 1](architecture-layout-1.md), [layout 2](architecture-layout-2.md), [layout 3](architecture-layout-3.md), [layout 4](architecture-layout-4.md).
- `packages/<component>/<crate>` owns product policy; `libs/<layer>/<crate>` owns shared mechanisms. `tools/dev` = stilra-dev, `tools/bench` = stilra-bench (dev never depends on it), `tools/tables` = stilra-tables (`just tables`).
- Root: docs, libs, nix, packages, scripts, tools, tool config dirs; README.md, LICENSE.md, AGENTS.md, Cargo/Nix manifests/locks and tool discovery files. `check-guards` enforces. [Handoff](../workflow/handoff.md); scratch/evidence in `.target/`.
- Libs layers, lowest first: platform (OS/hardware/pure models), support (logs, trace, test helpers), protocol (wire clients), toolkit (visual primitives/widgets), services (config/service mirrors), facade (app/lock-screen; packages count as facade).
- Five sys crates: sys (syscalls), sys-display (DRM/KMS/VT/evdev), sys-profiling (perf/heap), sys-pixels (SIMD), sys-vulkan (Vulkan). Only sys and sys-pixels are leaves; others use sys.
- Wm tiers: see layout 1 and `COMPONENT_TIERS`. `wm` is composition root (I/O, protocols, devices, surfaces, State); wm-portal, wm-wallpaper, wm-bench, stilra-profile are separate binaries.

## Conventions
| Rule | Why | Enforced by |
| --- | --- | --- |
| Libs depend on own/lower layer (platform < support < protocol < toolkit < services < facade); components on own crates/libs; tools on no workspace crate | acyclic graph, limited rebuilds | `check-crates` (`LAYERS`, `COMPONENTS`; reason per exception) |
| Extracted wm-* depend only on lower tiers, never wm | no reach into State | `check-crates` (`COMPONENT_TIERS`) |
| Crate ≤25000 source lines; larger wm, tools/dev, stilra-profile ratchet down | reviewable compile units | `check-guards`, `scripts/checks/crate-size-caps` |
| File ≤300 code lines; function ≤100; complexity 25, nesting 6, arguments 6 | cohesive units | `check-lines`, `line-limit-exempt`, clippy (`Cargo.toml`, `.cargo/clippy.toml`) |
| Unsafe only in five sys* crates behind safe wrappers; no `#![allow(unsafe_code)]` elsewhere; fixed `SYS_EDGES` | auditable boundary, avoid compiling unrelated sys crates | workspace `unsafe_code = "deny"`, `check-crates` (`UNSAFE_CRATES`, `UNSAFE_FILES`) |
| Extract policy State-free; host trait implemented by wm (`XwmHost`) when driving focus/layout/clipboard policy. Field context structs lighter but incomplete | isolated/testable policy | `COMPONENT_TIERS`, review |
| `io::Result` at I/O; small typed Error where matched; String only CLI args; no `Box<dyn Error>` in libs/facade/app or files, no new public `Result<_, String>` | match failure kinds | `check-guards`, `scripts/checks/error-result-baseline` |
| Only stilra-log for operator messages; no non-CLI println!/eprintln!; platform returns errors (existing below-log eprintln accepted); test/measure markers gated | centralized logs, journey marker protocol | review, `check-test-switches` |
| Bind Unix sockets via `stilra_os::private_socket` (private dir, owner-only mode, one framing) | private, consistent sockets | `check-guards` (named exceptions) |
| Virtual test clock only; WM_TEST_* and fixtures compile only with test-switches | no sleep/flakes or release switches | `check-vclock` (`vclock-time-allowlist`), `check-test-switches --release` |
| Vulkan only: GPU then lavapipe, otherwise fatal naming VK_ADD_DRIVER_FILES; Nix tests lavapipe | one path for effects/HDR/capture, no hidden driver failure | construction; [backends](../behavior/behavior-backends.md#renderer-selection-and-recovery) |
| No visual/recorded evidence in git (images, frame dumps, .trace, profile bundles, plans) | avoid stale evidence/history bloat | `check-guards` allowlist; commits and `<target>/journey-shots/` |
| Third-party crates registered ([dependencies](dependencies.md)) | own code kept if faster/can be faster | `check-deps` |

Named exceptions require reasons in `scripts/checks/` or `tools/dev/src/checks/`; caps/baselines only shrink.

## Wm notes
- wm-gpu = renderer core; wm's `render::gpu::Renderer` adds scene caches/State glue. wm-kms, wm-capture, wm-session are State-free cores; wm owns devices/streams/glue. Capture fd resolver is a function pointer, not generic.
- One client pixel copy: existing texture receives SHM damage in upload staging (`Surface::lazy`, `state/lazy.rs`, `libs/platform/sys-vulkan/src/vk/commit_copy.rs`), `Surface::pixels` empty. Capture/close ghosts/effects/HDR/banners/non-SHM readers use `State::materialize_pixels` to read texture back. Device loss repaints from next commit.
- If /dev/udmabuf opens and startup self-test passes, lazy commit holds wl_buffer; GPU copies damage from client pages at frame (`render/gpu/shm_holds.rs`, limits/refusals in `stilra_sys::shm_dmabuf`). Refusal copies that buffer normally; STILRA_SHM_IMPORT=0 forces all copies.
- Portal owns grants/delivery; panel rail/services; Files navigation/ops. Shared view state/layout/paint in stilra-ui; decode/input adaptors in app (image view). Reuse toolkit/facade.
- [Test policy](../testing/policy.md), [journeys](../testing/journey.md).

## Diagnostics
- Operator logs: stilra-log (`stilra_log::warn!` etc.). `stilra report` (Mod+Shift+F11, `--crash` after wm crash): one zip of session logs/facts; excludes app logs and secret-bearing files.
- `wm_core::trace`/`stilra_trace::Trace`: state changes for journeys/`--trace`, not logs; failures also log.
- `stilra_trace::profile` probes (`app::profiling`): spans when recording, free when off. `--dump`, `stilra report`, `--kms-plan`: on-demand text.

## Docs
- [Index](../README.md), [Behavior](../behavior/behavior.md), [coding](coding-guidance.md), [dependencies](dependencies.md), [performance](../performance/performance.md), [design](design-language.md), [client API](app-api.md).
- [Journeys](../testing/journey.md), [test policy](../testing/policy.md), [hardware](../testing/hardware-test.md), [profiling](../performance/profiling.md), [trace](../performance/trace.md), [Nix](../nix/nix.md), [usage profile](../performance/usage-profile.md).
