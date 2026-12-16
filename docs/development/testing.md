# Testing

- `just test-crates -p PACKAGE -- TEST_NAME`: package tests/journeys.
- `just journey [CASE]`: session tests.
- `just journey --full`: extended cases.
- `just vm-test`: session integration.

## Journeys

Write `tests/journey_*.rs` ([launcher](../../packages/launcher/stilra-seek/tests/journey_placement.rs), [Files](../../packages/file-manager/files/tests/journey_grid_names.rs)); assert visible results with bound waits.

- Prefer adding a step to an existing journey. New journeys need a different app, boot mode, fixture or meaningfully clearer separate failure.
- Journeys starting the same app with the same setup form one multi-step journey. When merging, keep every assertion, the Meta risk, doc and paths.
- Use shared helpers in [libs/support/journey](../../libs/support/journey/src/lib.rs) and [session fixtures](../../libs/support/journey-boot/src/gate.rs); never copy them.

## Harness

Journeys need user namespaces and Bubblewrap, isolating homes, sockets, services and networks.

Leases prevent reuse; [lifecycle checks](../../libs/support/journey-boot/examples/sandbox_lifecycle.rs) verify sandbox/fake teardown before release.

Advance virtual time before painting strictly increasing timestamps. Bus [fakes](../../libs/support/fakes/src/polkit.rs) re-own names.

Pointer fixtures click content; session peers test descriptors; disconnect fixtures shut down transport despite duplicates, asserting EOF and protocol invalidation.

## VM

KVM [CI](README.md#ci-verification) requires usable `/dev/kvm`; `vm-test REDUCED` proves only greeter boot.

[VM tests](../../nix/tests/session.nix) cover greetd/PAM login and rejection, input, keyring, Polkit, lock/unlock, logout and desktop switching under `vmtest`, not `release`. Log: `.target/logs/vm-test.log`.

Graphical-session.target readiness checks keep deadlines. `guest/session-diagnostics.json` captures process, DRM and journal state.

[Stress VM](../../nix/tests/stress.nix) verifies main, HEAD and [HEAD hidden-window lifecycle](hidden-workspaces.md) using one immutable worktree, independent sandboxes. Checks: scene identity, client destruction, memory, ZIP contents and timings.

## Hardware

Headless tests cannot prove GPU, display or input behavior; live KMS supports one display. Configure [NixOS](../usage/nix.md), select **Stilra** or run `stilra-session` from a TTY; keep another TTY/SSH ready.

[TTY launcher](../../scripts/dev/tty-check):

```sh
scripts/dev/tty-check --dry-run
scripts/dev/tty-check
```

Requires foreground text VT, no graphical session, SysRq (`kernel.sysrq=1`), SSH and a confirmed login from another device; reports trace/log paths.

Check display/input, launch/logout, window movement, fullscreen, scaling, hotplug and VT switching; inspect stale frames, lost input and settings. Recovery: `loginctl terminate-session ID` from another TTY/SSH. Record GPU, display, driver, commit and `stilra report`.

HDR and SHM GPU copy/exported scanout need hardware checks: modes, SDR fallback, VT color restoration. Direct scanout is off by default; `--scanout auto` needs fullscreen playback, popups, cursor movement and restored composition.
