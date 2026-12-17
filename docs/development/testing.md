# Testing

- `just test-crates -p PACKAGE -- TEST_NAME`: tests/journeys.
- `just journey [CASE]`: session tests; `--full`: extended.
- `just tool journey-skips LOG`: skips.
- `just vm-test`: session integration.

## Journeys

Write `tests/journey_*.rs` ([launcher](../../packages/stilra-launcher/main/tests/journey_placement.rs), [Files](../../packages/stilra-files/main/tests/journeys/journey_grid_names.rs)); a crate groups them in `tests/journeys/main.rs` (or `tests/<group>/main.rs`) with one `mod` per file, one link per group, cases `file::case`; assert visible results with bound waits.

- Prefer extending journeys; new ones need a different app, boot mode, fixture or clearer failure.
- Merge same-app, same-setup journeys, keeping every assertion, risk, doc and path.
- Wait for a click's focus and a window's map before acting.
- Booted journeys and `just session` screenshots use the default config and standard wallpaper ([config](../../tools/fixtures/standard-config)); cases add functional settings only.
- Use [journey helpers](../../libs/support/journey/src/lib.rs) and [session fixtures](../../libs/support/journey-boot/src/gate.rs); never copy them.

Sandbox only: `just test-crates -p CRATE -- NAME`, or `tools/scripts/dev/sandbox env cargo nextest run --features stilra-sys/test-switches -p CRATE -E 'test(NAME)'`. [nextest.toml](../../.config/nextest.toml) kills hangs. `cargo test` collides on `XDG_RUNTIME_DIR`.

- The sandbox clears its environment; pass extra variables as `env` arguments, or read `/etc/stilra/headless-fixtures`.
- Lavapipe: `VK_LOADER_LAYERS_DISABLE='*'`, `VK_DRIVER_FILES=$WM_APPS_MESA/share/vulkan/icd.d/lvp_icd*.json`.
- Scratch paths: `$TMPDIR`, never `/tmp`.
- Launch tool fixtures are Rust ([helpers](../../tools/launch/tests/launch_case/mod.rs)).
- Mesa shader cache: `<target>/journey-cache/mesa`; `STILRA_JOURNEY_COLD_CACHE=1` disables it.

## Harness

Journeys need user namespaces and Bubblewrap, isolating homes, sockets, services and networks. Leases prevent reuse; the tier-2 gate runs cases in parallel (`JOURNEY_BOOT_JOBS`, default by CPUs and RAM); [lifecycle checks](../../libs/support/journey-boot/examples/sandbox_lifecycle.rs) verify teardown before release.

Virtual time advances and `frame()` samples once app trees idle; `frame_unsettled(reason)` is allowlisted by `check-unsettled`. Disconnect fixtures assert EOF and protocol invalidation. `guest/session-diagnostics.json` captures process, DRM and journal state.

## Stand-ins

Fakes: `Timeline::fake()`, `WM_TEST_SHM_IMPORT_FAULT`, `FakeDisplay`, `Scene`; `just bench wm --head-only`. `stilra-fakes` keeps the gcr and keyring fakes behind its `polkit` feature (default on; only stilra-polkit tests need its crypto).

## Result cache

`just test-crates` skips a binary whose inputs (binary, package files, declared `inputs`, `STILRA_*`, `PATH`, toolchain, filter) match an earlier pass; failures and `flaky` tests never cache. Opt in per package: `[package.metadata.stilra-test-cache]` with `unit`, `integration`, `inputs` (`dir/*`: direct files). `--no-cache` runs all. Store: `.target/test-cache/`

## VM

KVM [CI](README.md#ci-verification) requires `/dev/kvm`; `vm-test REDUCED` proves only greeter boot. [VM tests](../../nix/tests/session.nix) cover greetd/PAM, input, keyring, Polkit, lock, logout and desktop switching under `vmtest` with Rust `stilra-vmtest` helpers. Log: `.target/logs/vm-test.log`. The [stress VM](../../nix/tests/stress.nix) checks main, HEAD and [hidden-window lifecycle](hidden-workspaces.md) in independent sandboxes: scene identity, client destruction, memory, ZIP contents, timings.

## Hardware

Headless tests cannot prove GPU, display or input behavior; live KMS supports one display. Configure [NixOS](../usage/nix.md), then run [`tools/scripts/dev/tty-check`](../../tools/scripts/dev/tty-check) (`--dry-run` first) from a foreground text VT with no graphical session, SysRq (`kernel.sysrq=1`), SSH and a confirmed login from another device. Recovery: `loginctl terminate-session ID` from another TTY or SSH. Checklist: [hardware checks](hardware-checks.md).

Compositor depends on `stilra-ui-core` alone: widget edits leave `flow-test -p stilra-wm` at 0.1 s (was 9 s).
