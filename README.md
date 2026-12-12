# Stilra

> Stilra is early and unstable. Expect breakage.
> I build it for my own use, and everyone is welcome to use it and contribute.
> See [For developers](#for-developers) to get started.

Stilra is a tiling Wayland desktop for Linux, written in Rust.

## Features

- **The compositor** tiles windows automatically across ten workspaces.
  Preview workspaces, customize layouts, float windows and run X11 apps
  through XWayland.
- **Seek** finds apps and files and doubles as a calculator.
- **The panel** includes a dock, calendar and controls for audio, brightness
  and networking. Media controls let you jump to a point in a recording.
- **Notifications** support history and inline replies in compatible apps.
  The panel alerts you when an internet or VPN connection fails.
- **Files** offers list and grid views, thumbnails, bookmarks, archives with
  optional ZIP encryption, Trash, file properties and file pickers.
- **Task Manager** shows running processes and performance graphs for CPU,
  memory, disk, network and GPU usage where available.
- **The screenshot editor** lets you draw, add text, blur and pixelate.
- **Screen sharing** lets you choose a display, window or region and switch
  to private mode during a share.
- **Display settings** include fractional scaling, HDR, VRR and night color
  where supported.
- **Configuration** reloads as you change themes, wallpaper and keybindings.
- **Global shortcuts** let approved apps respond to keys and mouse buttons
  while in the background.
- **Session controls** include a lock screen, power menu, PolicyKit
  authentication and an optional greetd login screen.

## Requirements

- x86_64 Linux with [Nix](https://nixos.org/download/), `nix-command` and flakes
  enabled. Nix is currently the supported installation method.
- A local DRM/KMS login session with a working graphics driver. Stilra uses
  Vulkan, falling back to Mesa's slower software Vulkan driver (lavapipe).
  Without either, the compositor cannot start.
- Live KMS currently supports one connected display. Multi-monitor support
  on physical hardware is not ready; HDR and direct scanout still need
  hardware verification.
- Alacritty or Foot for the default terminal shortcut, or your own configured
  terminal. Seek is included in the desktop bundle.

## Install with Nix

Install the default-branch bundle:

```sh
nix profile install github:HenrikDK2/Stilra#desktop
```

Development branch (may not build or run):

```sh
nix profile install github:HenrikDK2/Stilra/WIP#desktop
```

From a local checkout, use `nix profile install .#desktop`.

### Configure with Nix

Add Stilra as a flake input:

```nix
inputs.stilra.url = "github:HenrikDK2/Stilra";
```

Use `github:HenrikDK2/Stilra/WIP` if you explicitly want the development branch.

- **NixOS:** import `inputs.stilra.nixosModules.stilra` and set
  `programs.stilra.enable = true` to install the Wayland session and components.
- **Home Manager:** import `inputs.stilra.homeManagerModules.stilra` and enable
  the same option to manage your personal settings.
- **Individual packages:** use `inputs.stilra.packages.x86_64-linux`.

See the [Nix configuration guide](docs/nix/nix.md) for examples and the
noncommercial package license policy.

## First start

With the NixOS module enabled, choose **Stilra** in your display manager.
Alternatively, log in on a local text console (TTY) and run:

```sh
stilra-session
```

Press **Super+Return** for a terminal, **Super+Space** for the launcher or
**Super+E** for Files.

To leave, press **Super+Shift+E**. **Ctrl+Alt+Backspace** is the emergency
exit shortcut outside a locked session. Keep another TTY or SSH connection
available while testing.

### Login

Keep your existing login screen, or enable Stilra's optional greetd greeter
on NixOS with `services.stilra.greeter.enable = true`. You can still select
another installed Wayland session.

## Default shortcuts

Mod is Super by default (usually the Windows key).

| Shortcut | Action |
| --- | --- |
| Mod+Return | Open the terminal (Alacritty, then Foot) |
| Mod+Space | Open Seek, or your configured launcher |
| Mod+E | Open Files |
| Mod+Arrow / Mod+Shift+Arrow | Focus / move a window |
| Mod+1–9, Mod+0 | Switch to workspace 1–9, or 10 |
| Mod+Shift+1–9, Mod+Shift+0 | Send a window to a workspace |
| Mod+W | Open the live workspace overview |
| Alt+Tab | Cycle windows (with Super as Mod) |
| Mod+Tab / Mod+Shift+Tab | Next / previous tiling layout |
| Mod+F / Mod+T | Toggle fullscreen / floating |
| Mod+left / right mouse drag | Float and move / resize a window |
| Mod+D or Alt+F4 | Close the focused window |
| Mod+N / Mod+S | Calendar / system dashboard |
| Mod+Shift+Space | Switch keyboard layout |
| Volume, mute and brightness keys | Adjust the setting |
| Super+M or microphone mute key | Mute / unmute the microphone |
| Print / Shift+Print | Screenshot editor / save the full output |
| Mod+Shift+P / Mod+Shift+X | Toggle sharing privacy / stop all captures |
| Ctrl+Alt+Delete | Open Task Manager |
| Mod+L / Mod+Escape | Lock the session / open the power menu |
| Mod+Shift+F11 | Save a diagnostic report |
| Mod+Shift+E | Exit Stilra |

See the [full keybinding reference](docs/behavior/behavior-input.md#keybindings).

### Global app shortcuts

Apps can request permission to use shortcuts in the background through the
[desktop portal](docs/behavior/behavior-capture.md#screen-sharing). Denying
background access leaves the app’s own keyboard shortcuts available when
it has focus.

Run `stilra shortcuts` to list registered shortcuts. Use
`stilra shortcuts manage APP` with an app ID from the list to assign a key
or mouse button, or remove a binding. You can omit `APP` when only one app
has registered shortcuts.

## Configure Stilra

Your config lives at `~/.config/stilra/config` (or
`$XDG_CONFIG_HOME/stilra/config`). Stilra creates it on first start if missing.
Unset options use built-in defaults.

Edit existing settings or blocks. For example:

```conf
terminal = foot

gaps {
    inner = 6
    outer = 6
}

output {
    scale = 1.25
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

Install Foot and use your own wallpaper path. The `output` block sets defaults;
a named block such as `output DP-1` overrides a specific display.

Valid changes reload while Stilra runs. Invalid changes keep the last working
settings. To check a config or view compositor defaults:

```sh
wm --check-config
wm --default-config
```

Home Manager: edit managed settings in Nix.
[Config reference](docs/behavior/behavior-config.md): layouts, app rules,
shortcuts, display settings and more.

## Packages

Install the bundle or individual Nix packages:

| Package | What it provides |
| --- | --- |
| `desktop` | Complete desktop bundle |
| `wm` | Compositor, session, wallpaper, portal and profiling tools |
| `stilra-seek` | App and file launcher |
| `panel`, `notifications` | Panel and notification daemon |
| `files`, `image-viewer` | File manager and image viewer |
| `stilra-task-manager` | Task Manager for system usage and process control |
| `screenshot` | Screenshot editor |
| `lock`, `osd`, `polkit` | Lock screen, indicators/power menu and authentication |
| `greeter` | Optional graphical login screen |

NixOS and Home Manager have `programs.stilra.components` toggles. Some
components can also be disabled in the shared config, such as `panel = off`,
`wallpaper = off` or `notifications = off`.

The lock screen requires the `stilra-lock` PAM service. NixOS configures it
for you; other setups need manual PAM configuration and `pamtester` before
using the lock. See the [session reference](docs/behavior/behavior-session.md).

## Share your screen

Start a share in your app, then choose a display, window or region.
The panel's LIVE indicator opens the list of active shares. Direct capture
requests ask for consent by default.

Use **Mod+Shift+P** for private mode and **Mod+Shift+X** to stop every capture.
Portal sharing requires session D-Bus, PipeWire, WirePlumber and
xdg-desktop-portal configured to use Stilra's backend.

See the [screen-sharing reference](docs/behavior/behavior-capture.md#screen-sharing).

## Browse files

Open Files with **Mod+E** or run `files ~/Downloads`. Enter opens a selected
item, Alt+Up goes to the parent folder, Ctrl+L enters a path, Ctrl+H shows
hidden files and Ctrl+1 / Ctrl+2 switches between list and grid.

To password-protect files, choose **Compress**, select **.zip** and turn on
**Encrypt**. AES-256 protects file contents. Names and metadata remain visible.
Use a ZIP reader that supports AES encryption to open the archive.

See the [Files reference](docs/behavior/behavior-files.md) for more.

## Monitor processes

Press **Ctrl+Alt+Delete**, search for **Task Manager** in Seek or run
`stilra-task-manager`. It opens on **Applications**. To start with all processes,
set `initial-view = all` in the `task-manager` block or set
`programs.stilra.settings.task-manager.initial-view = "all";` in Nix.

Select a resource card to see its graphs over the last
1, 5 or 15 minutes. **Ctrl+Tab** switches between the graphs and Processes.

Choose **Applications** and press **Enter** on a group to expand or collapse
its process tree. Group totals add up each process’s resident memory, so
shared memory can count more than once.

Use **Ctrl+F** to search. Press **Enter** on an individual process to open
Details and inspect its command line. Ctrl-click to select individual
processes or Shift-click to select a range.

You can suspend, resume or end your own processes and adjust their priority.
If Linux denies a priority change, the Nix package can request administrator
approval through [Polkit](docs/behavior/behavior-session.md#polkit-agent)
for the affected processes.

See the [Task Manager reference](docs/behavior/behavior-surfaces.md#task-manager)
for more controls.

## Troubleshooting

- **Startup errors:** check `stilra-session.log` and `wm.log` in
  `~/.local/state/stilra/logs` (or `$XDG_STATE_HOME/stilra/logs`).
  Use `STILRA_LOG=debug` for more detail. NixOS greeter logs are in
  `/var/lib/stilra-greeter/logs`.
- **Config errors:** `wm --check-config` reports file, line and column errors.
  An invalid startup config falls back to the built-in defaults.
- **Missing apps:** install the configured terminal or launcher, or change
  its command. Check the component settings and logs.
- **Graphics errors:** check your Vulkan driver. `wm --renderer software`
  selects lavapipe. See the [hardware testing guide](docs/testing/hardware-test.md).
- **Bug reports:** press Mod+Shift+F11 or run `stilra report` to create a
  `~/stilra-report-<date>-<time>.zip`. A compositor crash can also trigger a
  report automatically. Review the system details, session logs and config
  before sharing the file.

[Open an issue](https://github.com/HenrikDK2/Stilra/issues) with your hardware,
the branch/commit you tested, what happened and relevant diagnostics.

## For developers

```sh
git clone https://github.com/HenrikDK2/Stilra.git
cd Stilra
nix develop
```

Start with [AGENTS.md](AGENTS.md) for workspace instructions and the
[documentation index](docs/README.md) for behavior, architecture, testing,
performance and Nix integration.

See [desktop journeys](docs/testing/journey.md) for testing. Keep tests isolated
from your live desktop.

## License

Stilra is licensed under the [PolyForm Noncommercial 1.0.0](LICENSE.md) license.
You may use, modify and share it for noncommercial purposes under those terms.
Commercial use is not permitted. When redistributing, include the license
terms (or their URL) and the required notice:

`Copyright (c) 2026 HenrikDK2 (https://github.com/HenrikDK2/Stilra)`
