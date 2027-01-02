# Testing

- `just test-crates -p PACKAGE -- TEST_NAME`: [quick tests](quick-tests.md).
- `just journey [CASE]`: session tests; `--full`: extended.
- `just tool journey-skips LOG`: skips.
- `just vm-test`: ordered session integration.

## Journeys

Use `tests/<group>/main.rs`. Bound focus, mapping and replies by absolute deadlines. Catalog compiled `module::case` paths (`tests/all.rs`) or populated `journey_<case>` families. Isolate allocation probes (`count_thread_allocations`). `cargo nextest run -p stilra-wm --test pointer_gap --no-capture` measures blocked motion. `--test frame_alloc` asserts allocation-free warm SHM commits and frames, GPU-held where `/dev/udmabuf` imports.

- Merge only matching apps, boots, fixtures and failures. Preserve assertions, risks, docs and paths.
- Journeys and `just session` use default [config](../../tools/fixtures/standard-config) and wallpaper. Only override functional settings.
- Reuse [helpers](../../libs/support/journey/src/lib.rs) and [session fixtures](../../libs/support/journey-boot/src/gate.rs).
- Call `stilra_journey::clock_page` before spawning virtual-clock children.
- Sandbox only, inside `tools/scripts/dev/dev`: `tools/scripts/dev/sandbox env cargo nextest run --features stilra-sys/test-switches -p CRATE -E 'test(NAME)'`. [nextest.toml](../../.config/nextest.toml) kills hangs; `cargo test` collides on `XDG_RUNTIME_DIR`.
- Sandbox clears variables. Use `env` or `/etc/stilra/headless-fixtures`. Mount `/bin/sh` and `/bin/bash` read-only. Only headless sandboxes select `WM_APPS_MESA` for Xwayland EGL/GBM. Other drivers remain unchanged.
- Scratch: `$TMPDIR`, never `/tmp`. Rust launch fixtures ([helpers](../../tools/launch/tests/launch_case/mod.rs)).

## Harness

Bubblewrap user namespaces isolate homes, sockets, services and networks. Leases prevent reuse. `JOURNEY_BOOT_JOBS` defaults to CPU/cgroup memory limits. [Teardown checks](../../libs/support/journey-boot/examples/sandbox_lifecycle.rs) use `NSpid` to exclude restricted host processes. Ambiguous membership fails.

App journeys rebuild wallpaper and [`journey-wm`](../../packages/stilra-wm/journey/src/host.rs) per run; one descriptor carries exact-length BGRA frames and little-endian RGB codes. In-process WM fixtures drain expired fence timers. Skips include first timers. `frame()` awaits idle trees and fences. `frame_unsettled(reason)` needs a `check-unsettled` entry. Disconnect fixtures assert EOF and protocol invalidation.

Fakes: `Timeline::fake()`, `WM_TEST_SHM_IMPORT_FAULT`, `FakeDisplay`, `Scene`; `just bench wm --head-only`. `stilra-fakes` gates gcr and keyring fakes behind `polkit` (default on).

[VKMS](../../nix/tests/desktop-monitors.nix) checks overview’s single-monitor CRC. [CI](ci.md) requires `/dev/kvm`. `just vm-test` rejects filters. `vm-test REDUCED` boots greeter only. [Session VM](../../nix/tests/session.nix) tests packaged login (PATH logging), greetd/PAM, input, keyring, Polkit, lock, logout and desktop switching. See `.target/logs/vm-test.log`. [Share VM](../../nix/tests/share.nix) checks lockout windows and reboot MAC bans. [Stress VM](../../nix/tests/stress.nix) checks [hidden-window lifecycle](hidden-workspaces.md), scene identity, client destruction, memory, ZIP and timings in isolated main/HEAD sandboxes.

## Result cache

`just test-crates` reuses passes when nextest inventories and readable inputs (binaries, package files, fixtures, tools, sandbox, filters) match. Per-package opt-in uses `[package.metadata.stilra-test-cache]` with `unit`, `integration`, `inputs` (`dir/*` selects direct files). Failures and `flaky` tests never cache. `--no-cache` runs all. Profiling reruns tests. `--doc` selects Cargo doctests. Store `.target/test-cache/`.

## HDR

WM tests check PQ codes/mirror damage; `vk_hdr_scene` checks Gamma 2.2 HDR. Measure luminance on hardware. [HDR evidence](quality-gates.md#display-and-hardware-evidence)

## Hardware

[Hardware setup](quality-gates.md#display-and-hardware-evidence)
