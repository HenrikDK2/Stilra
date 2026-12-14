# Testing

Run from the repository root in the [development environment](README.md). Select coverage with [Checks](checks.md).

| Command | Coverage |
| --- | --- |
| `just test-crates -p PACKAGE -- TEST_NAME` | Package test / journey |
| `just journey [CASE]` | Standard session tests / named case |
| `just journey --full` | Slower cases |
| `just vm-test` | Real session integration |

## Harness

Journeys require Linux user namespaces and Bubblewrap. Initial downloads need network access; tests isolate homes, sockets, services and networks. Outputs stay under `.target/`.

[Developer launcher tests](../../tools/launch/tests) cover preparation and session publication without graphical workloads.

Package cases use `tests/journey_*.rs`; follow [launcher](../../packages/launcher/stilra-seek/tests/journey_placement.rs) or [Files](../../packages/file-manager/files/tests/journey_grid_names.rs) examples. Session cases use the [harness](../../libs/support/journey-boot/src/gate.rs). Assert visible results, bound waits and reuse fixtures.

Advance virtual time before painting when checking strictly increasing timestamps.

## VM

Full coverage requires usable `/dev/kvm`. A successful `vm-test REDUCED` only proves greeter boot; [CI](README.md#ci-verification) requires full KVM coverage.

The [test definition](../../nix/tests/session.nix) exercises greetd/PAM login, wrong-password rejection, keyboard/pointer input, login keyring, Polkit, lock/unlock, logout and desktop switching. It uses `vmtest`, not the shipping `release` profile. Results: `.target/logs/vm-test.log`.

The [stress VM](../../nix/tests/stress.nix) verifies isolated branch runs and the [hidden-window lifecycle](hidden-workspaces.md), including scene identity, client destruction, phase memory checkpoints and archived evidence.

## Hardware

Headless tests/VMs cannot establish physical GPU, display or input behavior. Live KMS supports one connected display. Set up the [NixOS session](../usage/nix.md), select **Stilra** or run `stilra-session` from a local TTY; keep another TTY/SSH available.

Development [TTY launcher](../../scripts/dev/tty-check):

```sh
scripts/dev/tty-check --dry-run
scripts/dev/tty-check
```

Requires an active foreground text VT, no graphical-session environment, SysRq (`kernel.sysrq=1`), active SSH and a confirmed login from another device. It reports trace/log paths.

Check display/input, app launch/logout, window movement, fullscreen, scaling, hotplug and VT switching; inspect stale frames, lost input and restored settings. Use `loginctl list-sessions`, then `loginctl terminate-session ID` from another TTY/SSH if needed. Record GPU, display, driver, commit, reproduction steps and reviewed `stilra report`.

HDR remains hardware-unverified: check modes, SDR fallback and color restoration on VT switch/exit. Direct scanout is disabled by default; test `--scanout auto` with fullscreen playback, popups, cursor movement and return to composition. SHM GPU copy and exported GPU scanout targets also need hardware verification.
