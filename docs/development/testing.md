# Testing

Follow [setup](README.md) and [checks](checks.md).

- `just test-crates -p PACKAGE -- TEST_NAME`: package tests/journeys.
- `just journey [CASE]`: session tests.
- `just journey --full`: extended cases.
- `just vm-test`: session integration.

## Harness

Journeys need user namespaces and Bubblewrap. They isolate homes, sockets, services and networks; outputs: `.target/`.

Leases prevent reuse; [lifecycle checks](../../libs/support/journey-boot/examples/sandbox_lifecycle.rs) verify sandbox/fake teardown before directory release. Harness dependencies trigger DE CI.

[Launcher tests](../../tools/launch/tests) cover preparation/session publication without graphics.

Use `tests/journey_*.rs` ([launcher](../../packages/launcher/stilra-seek/tests/journey_placement.rs), [Files](../../packages/file-manager/files/tests/journey_grid_names.rs)) or [session fixtures](../../libs/support/journey-boot/src/gate.rs). Assert visible results, bound waits; reuse fixtures.

Advance virtual time before painting strictly increasing timestamps. Bus [fakes](../../libs/support/fakes/src/polkit.rs) re-own names.

Pointer fixtures click content. Session peers test descriptors. Disconnect fixtures shut down transport despite duplicates and assert EOF and protocol invalidation.

## VM

KVM [CI](README.md#ci-verification) requires usable `/dev/kvm`; `vm-test REDUCED` proves only greeter boot.

[VM tests](../../nix/tests/session.nix) exercise greetd/PAM login, wrong-password rejection, keyboard/pointer input, login keyring, Polkit, lock/unlock, logout and desktop switching under `vmtest`, not shipping `release`. Results: `.target/logs/vm-test.log`.

Bounded graphical-session.target readiness checks retain deadlines. `guest/session-diagnostics.json` captures process, DRM and journal state (20s plus 2s collection grace).

[Stress VM](../../nix/tests/stress.nix) verifies main, HEAD and [HEAD hidden-window lifecycle](hidden-workspaces.md). HEAD workloads share one immutable worktree, rerun Cargo and keep independent sandbox state and evidence. Checks cover scene identity, client destruction, memory checkpoints, ZIP contents and pipeline timings.

## Hardware

Headless tests/VMs cannot establish physical GPU, display or input behavior. Live KMS supports one connected display. Configure [NixOS](../usage/nix.md), select **Stilra** or run `stilra-session` from a local TTY; keep another TTY/SSH ready.

[TTY launcher](../../scripts/dev/tty-check):

```sh
scripts/dev/tty-check --dry-run
scripts/dev/tty-check
```

Requires active foreground text VT, no graphical-session environment, SysRq (`kernel.sysrq=1`), active SSH and confirmed login from another device; reports trace/log paths.

Check display/input, launch/logout, window movement, fullscreen, scaling, hotplug and VT switching; inspect stale frames, lost input and restored settings. Recovery: `loginctl list-sessions`, then `loginctl terminate-session ID` from another TTY/SSH. Record GPU, display, driver, commit, reproduction steps and reviewed `stilra report`.

HDR needs hardware checks of modes, SDR fallback and VT color restoration. Direct scanout defaults off; test `--scanout auto` with fullscreen playback, popups, cursor movement and restored composition. SHM GPU copy and exported scanout targets need hardware verification.
