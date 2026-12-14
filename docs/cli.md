# CLI

Stilra has commands for starting the desktop, checking configuration and controlling a running session. See [installation](nix/nix.md) for setup.

## Start the desktop

Choose **Stilra** in your display manager, or run this from a local TTY:

```sh
stilra-session
```

This starts the desktop on your display. For an isolated development session, use [the development tools](development/dev-shell.md).

## Configuration

Edit `~/.config/stilra/config` (`$XDG_CONFIG_HOME/stilra/config` when set). Valid changes reload automatically; invalid changes leave the last working settings active.

| Command | Purpose |
| --- | --- |
| `wm --check-config` | Validate your configuration. |
| `wm --check-config PATH` | Validate another configuration file. |
| `wm --default-config` | Print the defaults. |

See [configuration](behavior/behavior-config.md) for a small example.

## Desktop commands

Run these from a terminal in Stilra:

| Command | Purpose |
| --- | --- |
| `stilra hdr status` | Show HDR status. |
| `stilra hdr on` / `stilra hdr off` | Change HDR on a supported display. |
| `stilra shortcuts` | List applications' global shortcuts. |
| `stilra shortcuts manage APP` | Edit shortcuts for an app ID from that list. |
| `stilra report` | Save a diagnostic ZIP and print its location. |

Add `--persist` to an HDR change to save it. HDR still needs [hardware verification](testing/hardware-test.md).

`stilra report` also works from saved logs when the desktop has stopped. Review the ZIP before attaching it to an issue. See [diagnostics](behavior/behavior-diagnostics.md) if a command fails.

For build and test commands, see [development](development/dev-shell.md).
