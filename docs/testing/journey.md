# Desktop journey

## Overview
Real interactions and observable outcomes; Rust tests. Coverage in case notes.

## Agent quick reference
- Tier 1: `<package>/tests/journey_*.rs`, `libs/support/journey` (private compositor/virtual clock). Nextest: `scripts/dev/dev scripts/dev/stilra-dev test-crates -p PACKAGE -- journey_NAME`; `just gate --changed` covers changed crates + reverse dependencies. [Writing a case](#writing-a-case).
- Tier 2: `libs/support/journey-boot` runs a real session (greeter, lock, terminal, notifications, profiler, Firefox, dmabuf). `just journey [CASE...]` builds with `wm/testing` and runs `journey-boot gate` (per-merge set); `journey-boot gate --full` adds the slow cases (`firefox`, `dmabuf-rgba`, `profile-motion`, `profile-idle`, `profile-gpu`); `journey-boot case NAME` runs one.
- `just gate --changed` runs the tier-2 stage only when session code (wm, platform, greeter, lock, notifications, panel, files, profile, journey-boot) changed. A failed case fails the gate: no re-run, no nextest retry, no tolerated-red list.
- [Test policy](policy.md): failing-first, real interactions, no retries. `journey.shot(name)` → `<target>/journey-shots/<case>/`.
- Wait for actual interaction (`until`, `until_frame`), never real time or unrelated timeout-driven frames.
- Test switches (`WM_TEST_*`, fixture overrides, virtual clock) exist only with stilra-sys feature `test-switches` (flow builds, `test-crates`, harness crates); read them with `stilra_sys::test_var!`/`fixture_var!`. `stilra-dev check-test-switches --release` proves shipped binaries carry none.

## Writing a case
- `#[test]` in protected package; dev-deps `stilra-journey`, `stilra-sys`. `Meta`: risk, behavior contract, affected paths, virtual clock. Register `catalog!`.
- Run through `stilra_journey::run(&META, Options::default(), |journey| ...)`. Launch child apps with `journey.launch`, create in-process clients with `add_client`, and observe state or frame regions through `Control`, `Pixels` and `frame` helpers.
- Examples: [app launch and typing](../../packages/launcher/stilra-seek/tests/journey_placement.rs), [file grid pixels](../../packages/file-manager/files/tests/journey_grid_names.rs), [raw pointer input](../../packages/wm/wm/tests/journey_move_trails.rs).
- Plant product fault, prove red, revert, record 20/20 (`--stress-count 20`) and per-case time in commit. [Test policy](policy.md).

## Case notes
- [Part 1](journey-case-notes-1.md), [part 2](journey-case-notes-2.md); case names are historical Python names, each now a Rust case (`replaces:` in its `Meta`).

## NixOS VM
- [NixOS VM](journey-nixos-vm.md)
