# Testing hardware and harness details

Detail behind [testing](testing.md).

## Harness

Leases prevent reuse; [lifecycle checks](../../libs/support/journey-boot/examples/sandbox_lifecycle.rs) verify sandbox/fake teardown before release.

Pointer fixtures click content; session peers test descriptors; disconnect fixtures shut down transport despite duplicates, asserting EOF and protocol invalidation.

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
