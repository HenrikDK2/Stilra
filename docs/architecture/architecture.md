# Architecture

Stilra combines a compositor with separate desktop apps. Shared libraries provide mechanisms; each component owns its behavior.

## Design

[Design language](design-language.md) defines the desktop's appearance and interactions: shared controls, spacing, typography, motion, focus and scrolling. [Behavior contracts](../behavior/behavior.md) describe each user-facing flow; the [client API](app-api.md) connects app state to shared widgets.

## Layout

| Home | Responsibility | Map |
| --- | --- | --- |
| `packages/<component>/<crate>` | Desktop policy, apps and compositor | [Packages](architecture-layout-1.md) |
| `libs/<layer>/<crate>` | Reusable mechanisms | [Platform, protocols, toolkit](architecture-layout-2.md) · [Services, facade, support](architecture-layout-3.md) |
| `tools/` | Development, benchmarks, launchers and generators | [Tools](architecture-layout-3.md) |
| `scripts/`, `nix/` | Command wrappers, packaging and system integration | [Integration](architecture-layout-4.md) |

Library layers, lowest first: platform → support → protocol → toolkit → services → facade. Libraries use their own or lower layers; packages use their component and libraries; tools use only other tools. [Crate checks](../../tools/dev/src/checks/crates.rs) define test-harness exceptions and compositor tiers.

## Wm notes

| Work | Owner |
| --- | --- |
| Protocols, devices, surfaces and integration | `wm` and its `State` |
| Layout, focus and actions | `wm-core`; `wm-input` handles seat/input delivery |
| Scene caches and rendering | `wm::render::gpu::Renderer` joins `State` to the `wm-gpu` core |
| Display, capture and session mechanisms | `wm-kms`, `wm-capture`, `wm-session`; cores do not depend on `State` |
| X11 integration | `wm-xwayland` calls the compositor's `XwmHost` for focus, layout and clipboard |
| Desktop apps | Portal owns grants/delivery; panel owns rail/services; Files owns navigation/operations |

Extracted compositor crates depend only on lower [tiers](architecture-layout-1.md). `wm-portal`, `wallpaper`, `wm-bench` and `stilra-profile` run separately.

[Stall detection](../../libs/platform/sys/src/event/watchdog.rs) shares an atomic dispatch/progress stamp with one background checker. Idle waits clear the stamp; stalled dispatch raises `SIGALRM`, without per-turn watchdog syscalls.

[Buffer path details](architecture-layout-1.md#buffer-path) cover upload staging, held SHM buffers and CPU readback.

## Boundaries

[Component boundaries](component-boundaries.md) describe dependency, unsafe, UI, socket and test interfaces, plus existing source checks. [Dependencies](dependencies.md) records the third-party and in-tree implementation choices.

## Diagnostics

| Channel | Purpose |
| --- | --- |
| `stilra-log` | Operator messages and failures; `stilra report` collects session logs/facts, excluding app logs and secret-bearing files. [Report commands](../behavior/behavior-diagnostics.md#issue-report) |
| `wm_core::trace` / `stilra_trace::Trace` | State changes for journeys and `--trace`; operator logs carry failures |
| `stilra_trace::profile` / `app::profiling` | Spans only while recording; [profiler](profiler.md) and [trace formats](trace-contract.md) |
| `stilra-bench` | Cost rankings use estimated [workload weights](benchmark-weights.md) |

`--dump`, `stilra report` and `--kms-plan` provide on-demand diagnostics.

## Docs

[Project tour](../README.md) · [Development checks](../development/checks.md) · [Known limitations](limitations.md) · [Nix](../nix/nix.md).
