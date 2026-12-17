# Testing

- `just test-crates -p PACKAGE -- TEST_NAME`: package tests/journeys.
- `just journey [CASE]`: session tests.
- `just journey --full`: extended cases.
- `just vm-test`: session integration.

## Journeys

Write `tests/journey_*.rs` ([launcher](../../packages/stilra-launcher/main/tests/journey_placement.rs), [Files](../../packages/stilra-files/main/tests/journey_grid_names.rs)); `wm`: add a `mod` to `tests/<group>/main.rs`; assert visible results with bound waits.

- Prefer adding steps to existing journeys. New ones need a different app, boot mode, fixture or clearer failure.
- Merge same-app, same-setup journeys, keeping every assertion, Meta risk, doc and path.
- Booted journeys and `just session` screenshots use the default config plus the standard wallpaper ([config](../../tools/fixtures/standard-config)); cases add only functional settings, never appearance.
- Use [journey helpers](../../libs/support/journey/src/lib.rs) and [session fixtures](../../libs/support/journey-boot/src/gate.rs); never copy them.

Run only in the sandbox: `just test-crates -p CRATE -- NAME`, or `tools/scripts/dev/sandbox env cargo nextest run --cargo-profile flow --features stilra-sys/test-switches -p CRATE -E 'test(NAME)'`. Plain `cargo test` collides on `XDG_RUNTIME_DIR`.

- The sandbox clears its environment; pass extra variables as `env` arguments. Fixture variables need `/etc/stilra/headless-fixtures`, which the sandbox provides.
- Lavapipe: `VK_LOADER_LAYERS_DISABLE='*'` and `VK_DRIVER_FILES=$WM_APPS_MESA/share/vulkan/icd.d/lvp_icd*.json`.
- Scratch paths: `$TMPDIR`, never `/tmp`.
- Mesa shader cache: `<target>/journey-cache/mesa`; `STILRA_JOURNEY_COLD_CACHE=1` disables it.

## Harness

Journeys need user namespaces and Bubblewrap, isolating homes, sockets, services and networks. Leases prevent reuse; [lifecycle checks](../../libs/support/journey-boot/examples/sandbox_lifecycle.rs) verify sandbox and fake teardown before release.

Virtual time advances and `frame()` samples only once all app process trees idle; `frame_unsettled(reason)` is allowlisted by `check-unsettled`. Bus [fakes](../../libs/support/fakes/src/polkit.rs) re-own names. Disconnect fixtures assert EOF and protocol invalidation. Session readiness checks keep deadlines; `guest/session-diagnostics.json` captures process, DRM and journal state.

## Hardware stand-ins

Test-only seams, off in shipped builds: `Timeline::fake()` (`stilra-sys-display/fake-timeline`, enabled by wm `testing`) records release-point signals; `Imports<S>` in `shm_holds` takes a fake importer, and `WM_TEST_SHM_IMPORT_FAULT=step=errno[,...]` (`test-switches`) fails Vulkan import steps; `FakeDisplay` in the wm-kms timing tests lands flips after a settable delay; `testing::scene::Scene` gives real `wl_buffer`s. `just bench wm release` times `finish_dma_release` with 50 surfaces holding 2000 buffers each.

## VM

KVM [CI](README.md#ci-verification) requires `/dev/kvm`; `vm-test REDUCED` proves only greeter boot. [VM tests](../../nix/tests/session.nix) cover greetd/PAM, input, keyring, Polkit, lock, logout and desktop switching under `vmtest`. Log: `.target/logs/vm-test.log`. The [stress VM](../../nix/tests/stress.nix) checks main, HEAD and [hidden-window lifecycle](hidden-workspaces.md) in independent sandboxes: scene identity, client destruction, memory, ZIP contents, timings.

## Hardware

Headless tests cannot prove GPU, display or input behavior; live KMS supports one display. Configure [NixOS](../usage/nix.md), then run [`tools/scripts/dev/tty-check`](../../tools/scripts/dev/tty-check) (`--dry-run` first) from a foreground text VT with no graphical session, SysRq (`kernel.sysrq=1`), SSH and a confirmed login from another device. Recovery: `loginctl terminate-session ID` from another TTY or SSH. Checklist: [hardware checks](hardware-checks.md).
