# Stilra

> Stilra is in early development and is still unstable. Expect things to break.
> I build it for my own use, and everyone is welcome to use it and contribute.
> See [For developers](#for-developers) to get started.

Stilra is a tiling Wayland desktop for Linux. It brings together the `wm` compositor,
a panel, the `files` file manager, on-screen indicators and a power menu (`osd`),
a lock screen, wallpaper, and a screen-sharing portal.
You can install the desktop as a bundle or install its packages individually.

## Requirements

- The Nix flake targets x86_64 Linux. Enable Nix's `nix-command` and `flakes` features.
- To use Stilra interactively today, start from an existing Wayland desktop with a
  working graphics driver. Stilra uses software rendering by default, which works
  without Vulkan. Optional Vulkan rendering needs a working Vulkan driver and a
  usable render device. The nested compositor can display software buffers through
  the host, including when Vulkan is unavailable.
- Install a terminal and an app launcher if you want to use those shortcuts. The
  terminal defaults to `alacritty` with `foot` as a fallback. The launcher defaults to `lookapp`.

## Install with Nix

From a checkout of this repository, try Stilra without installing it, or put the
desktop bundle in your Nix profile.

```sh
nix run .#nested
nix profile install .#desktop
```

Replace `desktop` with `wm`, `panel`, `files`, `osd`, or `lock` to install just
that package. The `wm` package includes the `wallpaper` and `wm-portal` programs,
which you can enable or disable independently.

To use Stilra as an input in your own flake, add:

```nix
inputs.stilra.url = "github:HenrikDK2/Stilra";
```

With `stilra` in your flake's `outputs` arguments, use
`stilra.packages.x86_64-linux.desktop` for the bundle or select an individual package
from the same set.

### Configure with Nix

Import `homeManagerModules.stilra` and set `programs.stilra.enable = true` to
manage your desktop settings in Nix. Import `nixosModules.stilra` to add the
Wayland session and portal on NixOS. See [Configure Stilra with Nix](docs/nix/nix.md)
for a full example and the nixpkgs license policy.

## First start

With the NixOS Stilra module enabled, choose **Stilra** in SDDM, GDM or LightDM.
In a greetd session chooser select Stilra, or enter `stilra-session` as the command.
From a local text-console login, run `stilra-session`. The session uses one connected
output and your usual config. Press Ctrl+Alt+Backspace for an emergency logout, or
Mod+Shift+E to quit normally. Select Plasma at the next login to switch back.
Check `stilra-session.log` and `wm.log` under the [log directory](#troubleshooting)
for startup errors. See the [first hardware test](docs/testing/hardware-test.md).

For a preview inside an existing Wayland desktop, run `nix run .#nested` from the
checkout or `wm --backend nested`. Stilra opens in its own resizable window. The left rail shows workspaces, apps,
status controls and a clock. Open an app to see it tile into the workspace.
Click inside the window to capture input when the host supports shortcut
inhibition. Press Right Ctrl to release it (`nested-host-key` in the config).
On hosts without shortcut inhibition, use Alt as the shortcut modifier.
Exit with Mod+Shift+E.

To try a different window size on a private D-Bus session, run:

```sh
nix run .#nested -- --size 1280x720 --private-bus
```

With `--private-bus`, the preview uses its own session bus. Add `--config FILE`
with the path to an existing config file if you want to keep preview settings
separate. By default it uses your usual Stilra config. From a checkout,
`nix develop -c just desktop` also starts a nested preview and accepts the same
options.

## Login

On NixOS, enable `services.stilra.greeter.enable` in `nixosModules.stilra` for Stilra’s greetd login screen. It preselects Stilra and lets you choose another installed Wayland session. With the option disabled, you can select Stilra from your existing display manager, including SDDM or GDM. The greetd login screen uses the compositor’s live KMS backend.

## Default shortcuts

Mod is Super (usually the Windows key), or Alt when the nested host cannot
inhibit shortcuts. The defaults are listed in the [keybinding spec](docs/behavior/behavior-input.md#keybindings).

| Shortcut | Action |
| --- | --- |
| Mod+Return | Open the terminal (`alacritty`, with `foot` as a fallback) |
| Mod+Space | Open the launcher (`lookapp` by default) |
| Mod+E | Open Files |
| Mod+L | Lock the session |
| Mod+Escape | Open the power menu |
| Volume, mute, mic mute and brightness keys | Adjust the setting and show its indicator |
| Caps Lock | Toggle Caps Lock and show its state |
| Mod+Arrow | Focus in that direction |
| Mod+Shift+Arrow | Move the window in that direction |
| Mod+F | Toggle fullscreen |
| Mod+N / Mod+S | Open the calendar / status dashboard |
| Mod+T | Toggle floating |
| Mod+left-button drag | Float and move the window |
| Mod+right-button drag | Float and resize the window |
| Mod+Tab / Mod+Shift+Tab | Cycle to the next / previous layout |
| Mod+1 through 9, Mod+0 | Switch to workspace 1 through 9, or 10 |
| Mod+Shift+1 through 9, Mod+Shift+0 | Send the window to workspace 1 through 9, or 10 |
| Mod+D or Alt+F4 | Close the focused window |
| Mod+Shift+E | Exit Stilra |
| Mod+Shift+S | Pick a new source for the newest switchable share |
| Mod+Shift+P | Toggle private mode for sharing |
| Mod+Shift+X | Stop all captures |
| Print | Open the screenshot picker and save the selection as a PNG |

## Configure Stilra

The config file is `$XDG_CONFIG_HOME/stilra/config`, usually
`~/.config/stilra/config`. On first start `wm` creates the default file if it is
missing. Panel, wallpaper and the portal can add their own missing blocks.
Settings you omit use built-in defaults. Run `wm --default-config` to print the
compositor defaults.

Edit existing blocks in the file. This example sets two launch commands,
adjusts an output, changes two shortcuts, switches the panel to its light
palette, and sets a wallpaper and accent color.

```text
terminal = alacritty
launcher = wofi --show drun

output WM-1 {
    scale = 1.5
}

keybinds {
    Mod+W = launcher
    Mod+Space = none
}

panel {
    clock = 24h
}

wallpaper {
    path = ~/Pictures/wallpaper.png
    mode = fill
}

theme {
    accent = #3465a4
}
```

`WM-1` is the first nested output. Use `Mod` in shortcut definitions to follow
the current modifier. `none` removes a binding. Install `wofi` if you use the
launcher example and replace the wallpaper path with your image.

Save to apply valid changes while Stilra is running. To validate from a shell
with the `wm` package installed, run:

```sh
wm --check-config
```

Pass a file path after `--check-config` to check a different file.
Validation prints errors with line and column numbers without starting the
compositor or writing a file. See the [config reference](docs/behavior/behavior-config.md)
for more settings.

## Choose your components

| Component | How to enable or disable it |
| --- | --- |
| Compositor (`wm`) | Install `wm` or `desktop` and start it through the nested preview. Exit with Mod+Shift+E. |
| Panel | Install `panel` or `desktop`. Set `panel = off` at the top level, or `enabled = no` in the `panel` block, to stop it. Restore the defaults to enable it. |
| Wallpaper | Included with `wm`. Set `wallpaper = off` at the top level to disable it, or `wallpaper = on` to enable it. |
| Portal | Included with `wm`. Set the environment variable `WM_PORTAL` to an empty value before starting Stilra to disable it, or leave it unset for normal startup. |
| Files | Install `files` or `desktop`. It opens on demand. Leave the package out of a component-by-component install, or remove or change its shortcut in `keybinds`. |
| Polkit agent | Install `polkit` or `desktop` for session authentication dialogs. See [Polkit setup](docs/behavior/behavior-session.md#polkit-agent). |
| OSD | Install `osd` or `desktop`. Shortcuts start it on demand. Leave it out of a component-by-component install to disable the indicators and power menu. |
| Lock | Install `lock` or `desktop` to enable the lock command and logind watcher. The NixOS module configures the `stilra-lock` PAM service. On other systems configure its authentication and account stacks and install `pamtester` before locking. Press Enter with an empty field to start a PAM-configured fingerprint check. |

## Share your screen

For apps that use the desktop portal, have a working session D-Bus, PipeWire
1.6.11, WirePlumber, and `xdg-desktop-portal` on your system. The `wm` package ships Stilra's backend
and registration files. The session needs to be able to find those files and
select the `wm` backend for ScreenCast and Screenshot.

Start sharing from your app, then choose a display, window, or region in the
picker. The panel's LIVE indicator opens a list of active shares with stop
controls. Press Mod+Shift+X to stop all captures. Apps that capture directly
prompt for consent by default. See the [screen-sharing reference](docs/behavior/behavior-capture.md#screen-sharing).

## Browse files

Press Mod+E in Stilra, click Files in the panel if it is pinned, or run `files`
in a Wayland session. For example, `files ~/Downloads` opens that folder.
Press Enter to open the selected item, Alt+Up to go to its parent folder,
or Ctrl+L to type a path. Type in the file list to filter it, use Ctrl+H to
show hidden files, and use Ctrl+1 or Ctrl+2 to switch between list and grid.

## Troubleshooting

- **Startup or component errors:** Each component logs to stderr and to
  `$XDG_STATE_HOME/stilra/logs` (default `~/.local/state/stilra/logs`). On NixOS,
  the greeter and its compositor use `/var/lib/stilra-greeter/logs`.
  Run `stilra-logs` from the wm package, or `nix develop -c just logs` from
  a checkout. For input warnings, use `stilra-logs --follow --component input --level warn`.
  Use `--dir PATH` for another log directory and `--since DATE` for a time cutoff.
  Start the affected process with `STILRA_LOG=debug` or `STILRA_LOG=input=debug`
  for more detail.
- **Crash reports:** Look for the report path on stderr or a `crash-*.log` file
  in the log directory. After a compositor crash, `stilra-session` saves
  `~/stilra-crash-<time>.zip` automatically (newest 5 kept); upload that file.
  Run `stilra-crash-report` to make one by hand. Run `stilra-logs --bundle stilra-report.tar.gz`
  to collect logs, crash reports, and OS and kernel details. Review the bundle
  before sharing it because it may contain command arguments, paths and device names.
- **Config errors:** Check the line and column with `wm --check-config`. If a
  save is invalid, Stilra keeps the last working settings and shows an error
  banner. If the file is invalid at startup, it loads the built-in defaults.
- **Missing panel, wallpaper or portal:** Check the startup log and the
  component settings. `wm` looks for these programs next to its executable and
  then on `PATH`. If a shortcut reports a missing app, install the program or
  change the command in the config.
- **Black window or GPU error:** Try the nested preview with its default software
  renderer, or start the installed compositor with
  `wm --backend nested --renderer software`. If a running Vulkan device is
  lost, Stilra logs the reason and switches to software rendering.

## For developers

See [docs/](docs/README.md) for behavior, architecture, testing and performance, and
[AGENTS.md](AGENTS.md) for workspace instructions.

## License

Stilra is free to use, modify, and share for noncommercial purposes under
PolyForm Noncommercial 1.0.0. Keep the required copyright notice,
`Copyright (c) 2026 HenrikDK2`, as written in the license. When you share a
copy, include the notice and the license terms or their URL. The license
forbids commercial use and selling Stilra.
See [LICENSE.md](LICENSE.md) for the full terms.
