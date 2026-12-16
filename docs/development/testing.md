# Testing

- `just test-crates -p PACKAGE -- TEST_NAME`: package tests/journeys.
- `just journey [CASE]`: session tests.
- `just journey --full`: extended cases.
- `just vm-test`: session integration.

## Journeys

Write `tests/journey_*.rs` ([launcher](../../packages/launcher/stilra-seek/tests/journey_placement.rs), [Files](../../packages/file-manager/files/tests/journey_grid_names.rs)); assert visible results with bound waits.

- Prefer adding a step to an existing journey. New journeys need a different app, boot mode, fixture or clearer failure.
- Merge same-app, same-setup journeys, keeping every assertion, Meta risk, doc and path.
- A case needing something the host may lack (GPU feature, PipeWire, a device) asks `stilra_test::needs(case, capability, check)` (`stilra_journey::needs`) first and returns on `false`. The skip prints `journey-skip: CASE: needs CAP: WHY` (and appends to `STILRA_JOURNEY_SKIPS`), never counts as a pass, and `scripts/checks/journey_skips.py` totals skips apart from passes. Under `CI`, a capability the image provides (`CI_PROVIDES`, or `STILRA_CI_PROVIDES`) panics instead of skipping. No ad-hoc `return` on a host check.
- Use [journey helpers](../../libs/support/journey/src/lib.rs) and [session fixtures](../../libs/support/journey-boot/src/gate.rs); never copy them.

Run only in the sandbox: `just test-crates -p CRATE -- NAME`, or `scripts/dev/sandbox env cargo nextest run --cargo-profile flow --features stilra-sys/test-switches -p CRATE -E 'test(NAME)'`. Plain `cargo test` collides on `XDG_RUNTIME_DIR`.

- The sandbox clears its environment; pass extra variables as `env` arguments. Fixture variables need `/etc/stilra/headless-fixtures`, which the sandbox provides.
- Lavapipe: `VK_LOADER_LAYERS_DISABLE='*'` and `VK_DRIVER_FILES=$WM_APPS_MESA/share/vulkan/icd.d/lvp_icd*.json`.
- Scratch paths: read `$TMPDIR`; never hard-code `/tmp`.
- Mesa shader cache: `<target>/journey-cache/mesa`; `STILRA_JOURNEY_COLD_CACHE=1` disables it.

## Harness

Journeys need user namespaces and Bubblewrap, isolating homes, sockets, services and networks. Leases prevent reuse; [lifecycle checks](../../libs/support/journey-boot/examples/sandbox_lifecycle.rs) verify teardown.

Advance virtual time before painting strictly increasing timestamps. Bus [fakes](../../libs/support/fakes/src/polkit.rs) re-own names. Pointer fixtures click content; disconnect fixtures assert EOF and protocol invalidation.

## VM

KVM [CI](README.md#ci-verification) requires `/dev/kvm`; `vm-test REDUCED` proves only greeter boot. [VM tests](../../nix/tests/session.nix) cover greetd/PAM, input, keyring, Polkit, lock, logout and desktop switching under `vmtest`. Log: `.target/logs/vm-test.log`. `guest/session-diagnostics.json` captures process, DRM and journal state. [Stress VM](../../nix/tests/stress.nix) checks HEAD and [hidden-window lifecycle](hidden-workspaces.md) in independent sandboxes.

## Hardware

Headless tests cannot prove GPU, display or input behavior. Configure [NixOS](../usage/nix.md), select **Stilra** or run `stilra-session` from a TTY; keep another TTY/SSH ready. [TTY launcher](../../scripts/dev/tty-check): `scripts/dev/tty-check --dry-run`, then `scripts/dev/tty-check`. Requires a foreground VT, no graphical session, SysRq (`kernel.sysrq=1`), SSH and a confirmed login from another device. Recovery: `loginctl terminate-session ID` from another TTY/SSH. Record GPU, display, driver, commit, `stilra report`.

Check display/input, launch/logout, window movement, fullscreen, scaling, hotplug and VT switching. HDR and SHM GPU copy/exported scanout need hardware checks: modes, SDR fallback, VT color restoration. Direct scanout is off by default; `--scanout auto` needs fullscreen playback, popups, cursor movement and restored composition.
