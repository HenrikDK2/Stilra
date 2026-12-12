# Desktop journey

## Overview
Rust journeys follow [test policy](policy.md); see [case notes](#case-notes).

## Agent quick reference
- Tier 1: `<package>/tests/journey_*.rs`, `libs/support/journey` (private compositor/buses, virtual clock). Nextest: `scripts/dev/dev scripts/dev/stilra-dev test-crates -p PACKAGE -- journey_NAME`; `just gate --changed` covers changed crates + reverse dependencies. [Writing a case](#writing-a-case).
- Tier 2: `libs/support/journey-boot` real session (greeter, lock, terminal, notifications, profiler, Firefox, dmabuf). `just journey [CASE...]` builds with `wm/testing` and runs `journey-boot gate` (per-merge set); `journey-boot gate --full` adds slow cases (`firefox`, `dmabuf-rgba`, `profile-motion`, `profile-idle`, `profile-gpu`); `journey-boot case NAME` runs one.
- `just gate --changed` runs tier 2 only if session code (wm, platform, greeter, lock, notifications, panel, files, profile, journey-boot) changed. Failed case fails gate.
- [Test policy](policy.md): interactions, event waits, failing-first, reruns, [fresh shots](policy.md#nothing-stored).
- Test switches (`WM_TEST_*`, fixture overrides, virtual clock) require `stilra-sys` feature `test-switches` (flow builds, `test-crates`, harness crates); read via `stilra_sys::test_var!`/`fixture_var!`. `stilra-dev check-test-switches --release` proves none ship.

## Writing a case
- `#[test]` in protected package; dev-deps `stilra-journey`, `stilra-sys`. `Meta`: risk, behavior contract, affected paths, virtual clock. Register `catalog!`.
- `stilra_journey::run(&META, Options::default(), |journey| ...)`: child apps via `journey.launch`, in-process clients via `add_client`; observe state/frame regions via `Control`, `Pixels`, `frame`.
- Examples: [app launch and typing](../../packages/launcher/stilra-seek/tests/journey_placement.rs), [file grid pixels](../../packages/file-manager/files/tests/journey_grid_names.rs), [raw pointer input](../../packages/wm/wm/tests/journey_move_trails.rs).
- Follow [failing-first](policy.md#handling-failures); record results and per-case time.

## Case notes
Old Python case names map to Rust cases via `replaces:` in `Meta`.
- [Part 1: greeter, terminal, profiling, wallpaper, notifications, panel, dock](journey-case-notes-1.md).
- [Part 2: sharing, portal, lock, DMA-BUF, logs, launcher, windows, Calendar, Files](journey-case-notes-2.md).

## NixOS VM
- [NixOS VM](journey-nixos-vm.md)
