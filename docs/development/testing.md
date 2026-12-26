# Testing

- `just test-crates -p PACKAGE -- TEST_NAME`: [quick tests](quick-tests.md).
- `just journey [CASE]`: session tests; `--full`: extended.
- `just tool journey-skips LOG`: skips.
- `just vm-test`: ordered session integration.

## Journeys

Group in `tests/<group>/main.rs`. Set absolute focus, mapping and reply deadlines. Catalog compiled `module::case` paths (`tests/all.rs`) or populated `journey_<case>` families. Isolate allocation probes. `cargo nextest run -p stilra-wm --test pointer_gap --no-capture` measures blocked motion across staggered displays.

- Merge only matching apps, boots, fixtures and failures. Preserve assertions, risks, docs and paths.
- Journeys and `just session` use default [config](../../tools/fixtures/standard-config) and wallpaper. Only override functional settings.
- Reuse [helpers](../../libs/support/journey/src/lib.rs) and [session fixtures](../../libs/support/journey-boot/src/gate.rs).
- Call `stilra_journey::clock_page` before spawning virtual-clock children.
- Sandbox only, inside `tools/scripts/dev/dev`: `tools/scripts/dev/sandbox env cargo nextest run --features stilra-sys/test-switches -p CRATE -E 'test(NAME)'`. [nextest.toml](../../.config/nextest.toml) kills hangs; `cargo test` collides on `XDG_RUNTIME_DIR`.
- Sandbox clears variables. Use `env` or `/etc/stilra/headless-fixtures`. Mount `/bin/sh` and `/bin/bash` read-only. Only the headless sandbox uses `WM_APPS_MESA` for Xwayland EGL/GBM. Other hosts retain their driver settings.
- Scratch: `$TMPDIR`, never `/tmp`. Rust launch fixtures ([helpers](../../tools/launch/tests/launch_case/mod.rs)).

## Harness

Use user namespaces and Bubblewrap (isolated homes, sockets, services, networks). Leases prevent reuse. Tier-2 concurrency (`JOURNEY_BOOT_JOBS`) defaults to CPU/cgroup memory limits. [Lifecycle checks](../../libs/support/journey-boot/examples/sandbox_lifecycle.rs) verify teardown.

App journeys rebuild wallpaper and [`journey-wm`](../../packages/stilra-wm/journey/src/host.rs) per run. One shared descriptor carries successive exact-length BGRA frames and little-endian RGB codes. In-process WM fixtures drain expired fence timers. Skips include first timers. `frame()` awaits idle trees and fences. `frame_unsettled(reason)` needs a `check-unsettled` entry. Disconnect fixtures assert EOF and protocol invalidation.

Fakes: `Timeline::fake()`, `WM_TEST_SHM_IMPORT_FAULT`, `FakeDisplay`, `Scene`; `just bench wm --head-only`. `stilra-fakes` gates gcr and keyring fakes behind `polkit` (default on).

[VKMS](../../nix/tests/desktop-monitors.nix) verifies overview changes exactly one monitor’s CRC. KVM [CI](ci.md) requires `/dev/kvm`. `just vm-test` rejects case filters. `vm-test REDUCED` proves only greeter boot. [VM tests](../../nix/tests/session.nix) cover greetd/PAM, input, keyring, Polkit, lock, logout and desktop switching (`vmtest`, `stilra-vmtest`). Log: `.target/logs/vm-test.log`. [Stress VM](../../nix/tests/stress.nix) checks main, HEAD and [hidden-window lifecycle](hidden-workspaces.md) in independent sandboxes: scene identity, client destruction, memory, ZIP, timings.

## Result cache

`just test-crates` reuses passes with complete nextest inventories and matching readable inputs (binaries, package files, fixtures, tools, sandbox environment, filters). Per-package opt-in uses `[package.metadata.stilra-test-cache]` with `unit`, `integration`, `inputs` (`dir/*` selects direct files). Failures and `flaky` tests never cache. `--no-cache` runs all. Profiling reruns tests. `--doc` selects Cargo doctests. Store `.target/test-cache/`.

## HDR

WM tests compare scaled/unscaled PQ codes and check partial mirror damage. Measure luminance on hardware. [HDR evidence](quality-gates.md#display-and-hardware-evidence)

## Hardware

[Hardware setup](quality-gates.md#display-and-hardware-evidence)
