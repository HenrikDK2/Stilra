# Testing

Use the [development environment](README.md); select coverage with [Checks](checks.md).

| Command | Coverage |
| --- | --- |
| `just test-crates -p PACKAGE -- TEST_NAME` | Package test / journey |
| `just journey [CASE]` | Standard or named session tests |
| `just journey --full` | Slower cases |
| `just vm-test` | Real session integration |

## Harness

Journeys require Linux user namespaces and Bubblewrap. Downloads need network; tests isolate homes, sockets, services and networks. Outputs: `.target/`.

[Developer launcher tests](../../tools/launch/tests) cover preparation and session publication without graphical workloads.

Packages use `tests/journey_*.rs` ([launcher](../../packages/launcher/stilra-seek/tests/journey_placement.rs), [Files](../../packages/file-manager/files/tests/journey_grid_names.rs)); sessions use the [harness](../../libs/support/journey-boot/src/gate.rs). Assert visible results, bound waits and reuse fixtures.

Advance virtual time before painting when checking strictly increasing timestamps.

Pointer fixtures click content, avoiding unrelated dialogs. Disconnect fixtures shut down transport despite duplicate descriptors; assert EOF and retain protocol invalidation checks.

## VM

KVM [CI](README.md#ci-verification) requires `/dev/kvm`; `vm-test REDUCED` proves only greeter boot.

[VM tests](../../nix/tests/session.nix) exercise greetd/PAM login, wrong-password rejection, keyboard/pointer input, login keyring, Polkit, lock/unlock, logout and desktop switching under `vmtest`, not shipping `release`. Results: `.target/logs/vm-test.log`. Bounded waits establish `graphical-session.target` readiness before its state assertion.

[Stress VM](../../nix/tests/stress.nix) verifies isolated branch runs and [hidden-window lifecycle](hidden-workspaces.md): scene identity, client destruction, phase memory checkpoints and archived evidence.

## Hardware

Headless tests/VMs cannot establish physical GPU, display or input behavior. Live KMS supports one connected display. Configure the [NixOS session](../usage/nix.md), select **Stilra** or run `stilra-session` from a local TTY; keep another TTY/SSH available.

[TTY launcher](../../scripts/dev/tty-check):

```sh
scripts/dev/tty-check --dry-run
scripts/dev/tty-check
```

Requires active foreground text VT, no graphical-session environment, SysRq (`kernel.sysrq=1`), active SSH and confirmed login from another device; reports trace/log paths.

Check display/input, app launch/logout, window movement, fullscreen, scaling, hotplug and VT switching; inspect stale frames, lost input and restored settings. Recovery: `loginctl list-sessions`, then `loginctl terminate-session ID` from another TTY/SSH. Record GPU, display, driver, commit, reproduction steps and reviewed `stilra report`.

HDR remains hardware-unverified: check modes, SDR fallback and color restoration on VT switch/exit. Direct scanout defaults off; test `--scanout auto` with fullscreen playback, popups, cursor movement and return to composition. SHM GPU copy and exported GPU scanout targets need hardware verification.
