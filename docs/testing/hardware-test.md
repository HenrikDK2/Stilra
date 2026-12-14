# Hardware testing

Live KMS currently supports one connected display. Headless tests and VMs cannot establish physical GPU, display or input behavior.

## First login

Set up the [NixOS session](../nix/nix-nixos.md), then choose **Stilra** in your display manager or start `stilra-session` from a local TTY. Keep another TTY or SSH connection available while testing.

Check that the display and input work, apps launch, and logout returns to the login screen. Use `stilra report` to collect diagnostics after a problem.

## Run on the text VT

For development builds, use the [TTY launcher](../../scripts/dev/tty-check) from the development shell:

```sh
scripts/dev/tty-check --dry-run
scripts/dev/tty-check
```

It requires an active foreground text VT, no graphical-session environment, SysRq enabled (`kernel.sysrq=1`), active SSH and a login from a second device. The launcher checks readiness and reports trace and log paths.

## What to check

Test window movement, fullscreen, display scaling, input hotplug and switching away from and back to the VT. Check for stale frames, lost input or settings that fail to restore. Record the GPU, display, driver, commit and reproduction steps with any report.

Use `loginctl list-sessions` to find the Stilra session; `loginctl terminate-session ID` ends it from another TTY or SSH connection.

## HDR scanout (unverified on hardware)

Check supported modes, SDR fallback and color restoration on VT switch and exit.

## Direct scanout (unverified on hardware)

Direct scanout is disabled by default. When testing `--scanout auto`, check fullscreen playback, popups, cursor movement and return to normal composition.

SHM GPU copy and exported GPU scanout targets also need hardware verification. See [known limitations](../architecture/limitations.md).
