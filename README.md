# Stilra

> Stilra is early and unstable; expect breakage.
> Built for my own use; everyone is welcome to use it and contribute.
> See [For developers](#for-developers) to get started.

Stilra is a tiling Wayland desktop for Linux: `wm` compositor, panel, `files`
file manager, indicators and power menu (`osd`), lock screen, wallpaper and
screen-sharing portal. Install the bundle or individual packages.

## Requirements

- The Nix flake targets x86_64 Linux. Enable Nix's `nix-command` and `flakes` features.
- Stilra needs a KMS login session and working graphics driver. Vulkan draws
  every frame on the GPU, or on slower lavapipe (Mesa's CPU Vulkan driver,
  included in the Nix packages). Without either, the compositor cannot start.
- For terminal/launcher shortcuts, install those apps. Defaults: `alacritty`
  (fallback `foot`) and `lookapp`.

## Install with Nix

From a checkout, try Stilra without installing, or install the bundle in your Nix profile:

```sh
nix profile install .#desktop
```

Replace `desktop` with `wm`, `panel`, `files`, `osd` or `lock` for one package.
`wm` includes `wallpaper` and `wm-portal`; enable/disable each independently.

For your own flake:

```nix
inputs.stilra.url = "github:HenrikDK2/Stilra";
```

With `stilra` in `outputs` arguments, use `stilra.packages.x86_64-linux.desktop`
for the bundle, or another package from the same set.

### Configure with Nix

For Nix-managed settings, import `homeManagerModules.stilra` and set
`programs.stilra.enable = true`. `nixosModules.stilra` adds the NixOS Wayland
session and portal. [Configure Stilra with Nix](docs/nix/nix.md): example and
nixpkgs license policy.

## First start

With the NixOS module enabled, choose **Stilra** in SDDM/GDM/LightDM or greetd.
In greetd you can enter `stilra-session`; from a local text login, run it directly.
One connected output, usual config. Ctrl+Alt+Backspace emergency logout;
Mod+Shift+E normal exit. Select Plasma next login to switch back.
Startup errors: `stilra-session.log`/`wm.log` in the [log directory](#troubleshooting).
[first hardware test](docs/testing/hardware-test.md).

## Login

On NixOS, `services.stilra.greeter.enable` in `nixosModules.stilra` enables the greetd login screen (live KMS). It preselects Stilra; other installed Wayland sessions remain available. Disable it to choose Stilra in your existing display manager (e.g. SDDM/GDM).

## Default shortcuts

Mod = Super (usually Windows key). [Keybinding spec](docs/behavior/behavior-input.md#keybindings).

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

Config: `$XDG_CONFIG_HOME/stilra/config`, usually `~/.config/stilra/config`.
First start creates missing defaults; panel, wallpaper and portal can add missing
blocks. Unset settings use built-in defaults. `wm --default-config` prints compositor defaults.

Edit existing blocks. Example: launch commands, output, shortcuts, panel light
palette, wallpaper and accent.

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

`WM-1`: first output. `Mod` follows the current modifier; `none` removes a binding.
Install `wofi` for this launcher example and use your own wallpaper path.

Save valid changes to reload live. With `wm` installed, validate:

```sh
wm --check-config
```

Pass a path after `--check-config` for another file. Prints line/column errors
without starting wm or writing. More: [config reference](docs/behavior/behavior-config.md).

## Choose your components

| Component | How to enable or disable it |
| --- | --- |
| Compositor (`wm`) | Install `wm` or `desktop` and start it through the Stilra session. Exit with Mod+Shift+E. |
| Panel | Install `panel` or `desktop`. Set `panel = off` at the top level, or `enabled = no` in the `panel` block, to stop it. Restore the defaults to enable it. |
| Wallpaper | Included with `wm`. Set `wallpaper = off` at the top level to disable it, or `wallpaper = on` to enable it. |
| Portal | Included with `wm`. Set the environment variable `WM_PORTAL` to an empty value before starting Stilra to disable it, or leave it unset for normal startup. |
| Files | Install `files` or `desktop`. It opens on demand. Leave the package out of a component-by-component install, or remove or change its shortcut in `keybinds`. |
| Polkit agent | Install `polkit` or `desktop` for session authentication dialogs. See [Polkit setup](docs/behavior/behavior-session.md#polkit-agent). |
| OSD | Install `osd` or `desktop`. Shortcuts start it on demand. Leave it out of a component-by-component install to disable the indicators and power menu. |
| Lock | Install `lock` or `desktop` to enable the lock command and logind watcher. The NixOS module configures the `stilra-lock` PAM service. On other systems configure its authentication and account stacks and install `pamtester` before locking. Press Enter with an empty field to start a PAM-configured fingerprint check. |

## Share your screen

Portal apps need working session D-Bus, PipeWire 1.6.11, WirePlumber and
`xdg-desktop-portal`. `wm` ships backend/registration files; the session must find
them and select the `wm` ScreenCast/Screenshot backend.

Start sharing in the app; pick display/window/region. Panel LIVE shows shares
and Stop controls. Mod+Shift+X stops all captures. Direct capture asks for consent
by default. [Screen-sharing reference](docs/behavior/behavior-capture.md#screen-sharing).

## Browse files

Open Files with Mod+E, its panel pin or `files` in Wayland (`files ~/Downloads`
opens that folder). Enter opens selection, Alt+Up parent, Ctrl+L path. Type in the
list to filter; Ctrl+H hidden files, Ctrl+1/2 list/grid.

## Troubleshooting

- **Startup or component errors:** Each component logs to stderr and to
  `$XDG_STATE_HOME/stilra/logs` (default `~/.local/state/stilra/logs`). On NixOS,
  the greeter and its compositor use `/var/lib/stilra-greeter/logs`.
  Read the files with any pager (`tail -f`, `grep`); logs are kept 7 days.
  Start the affected process with `STILRA_LOG=debug` or `STILRA_LOG=input=debug`
  for more detail.
- **Crash reports:** Look for the report path on stderr or a `crash-*.log` file
  in the log directory. After a compositor crash, `stilra-session` saves
  `~/stilra-report-<date>-<time>.zip` automatically; upload that file.
  Press `Mod+Shift+F11` or run `stilra report` to make one by hand: this session's
  logs, OS, kernel and GPU details, monitors, HDR state and your config. Review it
  before sharing because logs may contain command arguments, paths and device names.
- **Config errors:** Check the line and column with `wm --check-config`. If a
  save is invalid, Stilra keeps the last working settings and shows an error
  banner. If the file is invalid at startup, it loads the built-in defaults.
- **Missing panel, wallpaper or portal:** Check the startup log and the
  component settings. `wm` looks for these programs next to its executable and
  then on `PATH`. If a shortcut reports a missing app, install the program or
  change the command in the config.
- **Black screen or GPU error:** Start the installed compositor with
  `--renderer software` to draw on lavapipe instead of the GPU. If a running
  Vulkan device is lost, Stilra logs the reason and repaints on lavapipe. If the
  compositor reports no Vulkan driver, install Mesa's lavapipe or point
  `VK_ADD_DRIVER_FILES` at its `lvp_icd` manifest.

## For developers

[Docs](docs/README.md): behavior, architecture, testing, performance.
[AGENTS.md](AGENTS.md): workspace instructions.

## License

Stilra is free to use, modify, and share for noncommercial purposes under
PolyForm Noncommercial 1.0.0. Keep the required copyright notice,
`Copyright (c) 2026 HenrikDK2`, as written in the license. When you share a
copy, include the notice and the license terms or their URL. The license
forbids commercial use and selling Stilra.
See [LICENSE.md](LICENSE.md) for the full terms.
