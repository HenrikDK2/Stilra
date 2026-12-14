# Desktop journey

## Overview

Journeys drive input to visible results. Tier 1: package `tests/journey_*.rs` with [stilra-journey](../../libs/support/journey/src/lib.rs). Tier 2: real sessions with [journey-boot](../../libs/support/journey-boot/src/gate.rs).

## Commands

[Development environment](../development/dev-shell.md):

| Scope | Command |
| --- | --- |
| Tier-1 case/filter | `just test-crates -p PACKAGE -- TEST_NAME` |
| Normal tier-2 set / named cases | `just journey` / `just journey CASE...` |
| All tier-2 cases / slow cases only | `just journey --full` / `just journey --full-only` |

`just journey` builds with `wm/testing`, then runs `journey-boot gate`. Full-only: `firefox`, `dmabuf-rgba`, `profile-motion`, `profile-idle`, `profile-gpu`. Direct `journey-boot case NAME` accepts only [registered profiling/reload/log cases](../../libs/support/journey-boot/src/proflogs.rs). Failures fail the gate.

[Changed-scope gates](../development/checks.md#checks) select affected crates/reverse dependencies and session cases.

## Harness

| API/property | Behavior |
| --- | --- |
| `Meta`, `catalog!` | Case name/risk, behavior section, affected paths, clock and full-suite flag; catalog validates metadata. |
| `run(&META, Options::default(), \|journey\| ...)` | Case entry; `launch` starts apps, `add_client` adds in-process clients. |
| `Control`, `Pixels`, `frame` | Input/state access and visible frame inspection. |
| Virtual clock, `until`, `until_frame` | Cases/waits advance compositor time; performance/cadence cases can declare `RealTime`. |
| Sandbox | Private sockets/buses, home and process/network namespaces; no live display/input or host network. Render nodes and read-only DRM/PCI sysfs remain available. |

Sandbox setup can compile against the offline read-only Cargo registry into writable `.target`; case execution/timed measurements use prepared binaries. Unexpected warnings/errors fail cases.

`WM_TEST_*`, fixtures and virtual time require `stilra-sys/test-switches` (flow aliases/harness), read through `stilra_sys::test_var!`/`fixture_var!`. `just tool check-test-switches --release` checks exclusion from shipped binaries.

Examples: [launch/typing](../../packages/launcher/stilra-seek/tests/journey_placement.rs), [file-grid pixels](../../packages/file-manager/files/tests/journey_grid_names.rs), [pointer input](../../packages/wm/wm/tests/journey_move_trails.rs).

## Case notes

Coverage groups are not all runnable names; `Meta.replaces` maps old Python names to Rust tests.

- [Session, profiling, notifications, panel, dock](journey-case-notes-1.md)
- [Sharing, lock, launcher, windows, Calendar, Files](journey-case-notes-2.md)

## NixOS VM

[VM login/PAM coverage](journey-nixos-vm.md) · [Physical GPU/display coverage](hardware-test.md) · [Wider checks](../development/checks.md#checks)
