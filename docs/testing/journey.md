# Desktop journey

## Overview
Rust tests: real interactions, observable results. Coverage in case notes.

## Agent quick reference
- Tier 1: `<package>/tests/journey_*.rs`, `libs/support/journey` (private compositor/virtual clock). Nextest: `scripts/dev/dev scripts/dev/stilra-dev test-crates -p PACKAGE -- journey_NAME`; `just gate --changed` covers changed crates + reverse dependencies. [Writing a case](#writing-a-case).
- Tier 2: `libs/support/journey-boot` real session (greeter, lock, terminal, notifications, profiler, Firefox, dmabuf). `just journey [CASE...]` builds with `wm/testing` and runs `journey-boot gate` (per-merge set); `journey-boot gate --full` adds slow cases (`firefox`, `dmabuf-rgba`, `profile-motion`, `profile-idle`, `profile-gpu`); `journey-boot case NAME` runs one.
- `just gate --changed` runs tier 2 only if session code (wm, platform, greeter, lock, notifications, panel, files, profile, journey-boot) changed. Failed case fails gate; diagnostic reruns allowed, no automatic retry or tolerated-red list.
- [Test policy](policy.md): failing-first, real interactions, risk-based repeats. `journey.shot(name)` → `<target>/journey-shots/<case>/`.
- Wait for interaction (`until`, `until_frame`), never real time/unrelated timeout-driven frames.
- Test switches (`WM_TEST_*`, fixture overrides, virtual clock) require stilra-sys feature `test-switches` (flow builds, `test-crates`, harness crates); read them with `stilra_sys::test_var!`/`fixture_var!`. `stilra-dev check-test-switches --release` proves none in shipped binaries.

## Writing a case
- `#[test]` in protected package; dev-deps `stilra-journey`, `stilra-sys`. `Meta`: risk, behavior contract, affected paths, virtual clock. Register `catalog!`.
- Run `stilra_journey::run(&META, Options::default(), |journey| ...)`. Launch child apps: `journey.launch`; in-process clients: `add_client`; observe state/frame regions via `Control`, `Pixels`, `frame`.
- Examples: [app launch and typing](../../packages/launcher/stilra-seek/tests/journey_placement.rs), [file grid pixels](../../packages/file-manager/files/tests/journey_grid_names.rs), [raw pointer input](../../packages/wm/wm/tests/journey_move_trails.rs).
- Prove red on original defect (or targeted planted fault), then green with identical tests. Record risk-based repeat count, results and per-case time (20/20 via `--stress-count 20` where required). [Test policy](policy.md).

## Case notes
- [Part 1](journey-case-notes-1.md), [part 2](journey-case-notes-2.md); old Python case names, now Rust cases (`replaces:` in its `Meta`).

## NixOS VM
- [NixOS VM](journey-nixos-vm.md)
