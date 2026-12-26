# Testing

- `just test-crates -p PACKAGE -- TEST_NAME`: [quick tests](quick-tests.md).
- `just journey [CASE]`: session tests; `--full`: extended.
- `just tool journey-skips LOG`: skips.
- `just vm-test`: ordered session integration.
- `python3 tools/devtools/tests/branch.py`: branch ledger.

## Journeys

Journeys use `tests/<group>/main.rs`. Bound focus, map and reply waits. Integration tests (`tests/all.rs`) use `module::case`. Isolate allocation probes.

- Merge matching journeys only. Preserve assertions, risks, docs and paths. Separate apps, boots, fixtures or failures.
- Journeys and `just session` use default [config](../../tools/fixtures/standard-config) and wallpaper. Only override functional settings.
- Reuse [helpers](../../libs/support/journey/src/lib.rs) and [session fixtures](../../libs/support/journey-boot/src/gate.rs).
- Call `stilra_journey::clock_page` before spawning virtual-clock children.
- Sandbox only, inside `tools/scripts/dev/dev`: `tools/scripts/dev/sandbox env cargo nextest run --features stilra-sys/test-switches -p CRATE -E 'test(NAME)'`. [nextest.toml](../../.config/nextest.toml) kills hangs; `cargo test` collides on `XDG_RUNTIME_DIR`.
- Sandbox clears the environment: pass `env` arguments or read `/etc/stilra/headless-fixtures`.
- Lavapipe: `VK_LOADER_LAYERS_DISABLE='*'` (sandbox default), `VK_DRIVER_FILES=$WM_APPS_MESA/share/vulkan/icd.d/lvp_icd*.json`. Mesa cache `<target>/journey-cache/mesa` (`STILRA_JOURNEY_COLD_CACHE=1` disables). `STILRA_JOURNEY_TIMEOUT_SCALE` scales limits.
- Scratch: `$TMPDIR`, never `/tmp`. Rust launch [fixtures](../../tools/launch/tests/launch_case/mod.rs).

## Harness

Journeys need user namespaces and Bubblewrap (isolated homes, sockets, services, networks). Leases prevent reuse; tier 2 parallelises cases (`JOURNEY_BOOT_JOBS`, default from CPUs/RAM); [lifecycle checks](../../libs/support/journey-boot/examples/sandbox_lifecycle.rs) verify teardown.

App journeys rebuild [`journey-wm`](../../packages/stilra-wm/journey/src/host.rs). WM tests run in-process. Skips include first-timers. `frame()` samples idle trees. Register `frame_unsettled(reason)` in `check-unsettled`. Disconnect fixtures assert EOF and protocol invalidation. `guest/session-diagnostics.json` captures process, DRM and journal state.

Fakes: `Timeline::fake()`, `WM_TEST_SHM_IMPORT_FAULT`, `FakeDisplay`, `Scene`; `just bench wm --head-only`. `stilra-fakes` gates gcr and keyring fakes behind `polkit` (default on).

[VKMS](../../nix/tests/desktop-monitors.nix) verifies overview changes exactly one monitor’s CRC. KVM [CI](ci.md) requires `/dev/kvm`; `vm-test REDUCED` proves only greeter boot. [VM tests](../../nix/tests/session.nix) cover greetd/PAM, input, keyring, Polkit, lock, logout and desktop switching (`vmtest`, `stilra-vmtest`). Log: `.target/logs/vm-test.log`. [Stress VM](../../nix/tests/stress.nix) checks main, HEAD and [hidden-window lifecycle](hidden-workspaces.md) in independent sandboxes: scene identity, client destruction, memory, ZIP, timings.

## Result cache

`just test-crates` reuses passes when inputs (binary, package files, declared `inputs`, `STILRA_*`, `PATH`, toolchain, filter) match. Failures and `flaky` tests never cache. Per-package opt-in: `[package.metadata.stilra-test-cache]` with `unit`, `integration`, `inputs` (`dir/*`: direct files). `--no-cache` runs all. Store: `.target/test-cache/`

## HDR

[WM tests](../../packages/stilra-wm/main/src/render/views/tests/hdr/interaction.rs) check unscaled software popup output. Verify scaled luminance on hardware. Planes must preserve compositor gains. [Vulkan](../../libs/platform/sys-vulkan/tests/vk_hdr_ultrawide.rs) checks incremental/full SDR across x=4096 through both HDR paths.

## Hardware

Verify GPU, display and input physically. Configure [NixOS](../usage/nix.md), run [`tty-check`](../../tools/scripts/dev/tty-check) (`--dry-run` first) from a foreground text VT, no graphics, SysRq (`kernel.sysrq=1`), SSH and confirmed login from another device. Recovery: `loginctl terminate-session ID` over SSH or another TTY. Checklist: [hardware checks](hardware-checks.md).
