# CLI

Use these commands to check settings or control a running desktop.
[Installation](install.md) covers setup; [development](../development/README.md)
covers builds, tests and isolated sessions.

## Start the desktop

The [installation guide](install.md#install) covers `stilra-session` and
display-manager setup through the NixOS module.

## Configuration

| Command | Purpose |
| --- | --- |
| `stilra config check` | Validate current settings. |
| `stilra config check PATH` | Validate another file. |
| `stilra config default` | Print defaults. |

See [configuration](configuration.md) for file locations, syntax and reload behavior.

## Desktop commands

Run HDR and shortcut commands inside Stilra:

| Command | Purpose |
| --- | --- |
| `stilra hdr status` | Show HDR status. |
| `stilra hdr auto` | Switch for visible HDR content. |
| `stilra hdr on` / `stilra hdr off` | Select HDR explicitly. |
| `stilra shortcuts` | List registered app shortcuts. |
| `stilra shortcuts manage APP` | Edit bindings for an app ID from the list. |
| `stilra report` | Save a diagnostic ZIP. |

Add `--persist` to save an HDR change. See [display requirements](display.md#hdr)
and [troubleshooting](troubleshooting.md) for limitations and reporting problems.
