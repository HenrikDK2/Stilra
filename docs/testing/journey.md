# Desktop journey

## Overview
Use real interactions and observable outcomes; consult case notes for specific coverage. Every case is a Rust test.

## Agent quick reference
- Tier 1: `<package>/tests/journey_*.rs` on `libs/support/journey` (private compositor, virtual clock). Run through nextest: `scripts/dev/dev scripts/dev/stilra-dev test-crates -p PACKAGE -- journey_NAME`; `just gate --changed` runs the cases of every changed crate and its reverse dependencies. See [writing a case](#writing-a-case).
- Tier 2: `libs/support/journey-boot` runs a real session (greeter, lock, terminal, notifications, profiler, Firefox, dmabuf). `just journey [CASE...]` builds with `wm/testing` and runs `journey-boot gate` (per-merge set); `journey-boot gate --full` adds the slow cases (`firefox`, `dmabuf-rgba`, `profile-motion`, `profile-idle`, `profile-gpu`); `journey-boot case NAME` runs one.
- `just gate --changed` runs the tier-2 stage only when session code (wm, platform, greeter, lock, notifications, panel, files, profile, journey-boot) changed. A failed case fails the gate: no re-run, no nextest retry, no tolerated-red list.
- Failing-first: plant the product fault by hand; only the intended assertion failure counts, not setup failure or panic. Frames: `journey.shot(name)` writes under `<target>/journey-shots/<case>/`.
- Wait for actual interaction (`until`, `until_frame`), never real time or unrelated timeout-driven frames.
- Test switches (`WM_TEST_*`, fixture overrides, virtual clock) exist only with stilra-sys feature `test-switches` (flow builds, `test-crates`, harness crates); read them with `stilra_sys::test_var!`/`fixture_var!`. `stilra-dev check-test-switches --release` proves shipped binaries carry none.

## Writing a case
- Put each `#[test]` in the package it protects. Add `stilra-journey` and `stilra-sys` as dev-dependencies; declare a `Meta` naming the risk, behavior contract, affected paths and virtual clock, then register it with `catalog!`.
- Run through `stilra_journey::run(&META, Options::default(), |journey| ...)`. Launch child apps with `journey.launch`, create in-process clients with `add_client`, and observe state or frame regions through `Control`, `Pixels` and `frame` helpers.
- Examples: [app launch and typing](../../packages/launcher/stilra-seek/tests/journey_placement.rs), [file grid pixels](../../packages/file-manager/files/tests/journey_grid_names.rs), [raw pointer input](../../packages/wm/wm/tests/journey_move_trails.rs).
- Prove the case fails on a planted product fault, revert the fault, then record 20/20 passes (`--stress-count 20`) and per-case time in the commit body. See [test policy](policy.md).

## Case notes
- [Part 1](journey-case-notes-1.md), [part 2](journey-case-notes-2.md); case names are historical Python names, each now a Rust case (`replaces:` in its `Meta`).

## NixOS VM
- [NixOS VM](journey-nixos-vm.md)
