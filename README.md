# Stilra

A tiling Wayland desktop for Linux, written in Rust. Built for personal use; contributions welcome.

> Early and unstable. Expect breakage.

## 1. Meet the desktop

Windows tile across ten workspaces; float, rearrange or preview them without leaving the desktop. X11 apps run through XWayland.

| Open | What you get |
| --- | --- |
| [Seek and capture](docs/behavior/behavior-capture.md) | App/file search, calculator, screenshot editor, display/window/region sharing and private mode |
| [Panel](docs/behavior/behavior-panel.md) | Dock, calendar, audio, brightness, networking and media controls |
| [Files](docs/behavior/behavior-files.md) | Lists/grids, thumbnails, bookmarks, archives, encrypted ZIPs, Trash and pickers |
| [Desktop apps](docs/behavior/behavior-surfaces.md) | Notifications with history/replies, image viewer, Task Manager and power controls |
| [Display](docs/behavior/behavior-display.md) | Fractional scale, HDR, VRR and night color where supported |

## 2. Install and start

**Requirements:** x86_64 Linux; Nix with `nix-command` and flakes; a local DRM/KMS login session. Rendering needs Vulkan on a GPU or Mesa's slower lavapipe software driver. Install Alacritty or Foot, or configure another terminal.

Live KMS currently supports one connected display. Physical multi-monitor support is not ready; HDR and direct scanout still need hardware verification.

```sh
nix profile install github:HenrikDK2/Stilra#desktop
```

Choose **Stilra** in your display manager after enabling its NixOS module, or run this from a local TTY:

```sh
stilra-session
```

[Nix setup and packages](docs/nix/nix.md) covers Home Manager, the development branch, individual components and the optional greetd login screen. The lock screen needs `stilra-lock` PAM; NixOS supplies it. Other setups need [PAM configuration and testing](docs/behavior/behavior-session.md#session-lock) before locking.

## 3. Work with windows

`Mod` is Super by default (usually the Windows key).

| Keys | Action |
| --- | --- |
| Mod+Return / Mod+Space / Mod+E | Terminal / Seek / Files |
| Mod+Arrow / Mod+Shift+Arrow | Focus / move a window |
| Mod+1–9, Mod+0 / Mod+W | Workspace 1–10 / live overview |
| Mod+F / Mod+T | Fullscreen / floating |
| Print / Ctrl+Alt+Delete | Screenshot editor / Task Manager |
| Mod+L / Mod+Shift+E | Lock / exit Stilra |

[All shortcuts](docs/behavior/behavior-input.md#keybindings) · [Window behavior](docs/behavior/behavior-windowing.md) · [Global app shortcuts](docs/behavior/behavior-capture.md#global-shortcuts)

**Ctrl+Alt+Backspace** exits outside a locked session. Keep another TTY or SSH connection available while testing.

## 4. Make it yours

Edit `~/.config/stilra/config` (`$XDG_CONFIG_HOME/stilra/config` when set). Stilra creates it if missing; unset options use built-in defaults. Valid saves reload live; invalid edits keep the last working settings.

```sh
wm --check-config
wm --default-config
```

[Config syntax and example](docs/behavior/behavior-config.md#syntax) covers themes, wallpaper, layouts, apps and bindings. Edit Nix-managed settings through [Home Manager](docs/nix/nix-setup.md).

## 5. Find a problem

Check `~/.local/state/stilra/logs` or press **Mod+Shift+F11** (`stilra report`) to save a diagnostic ZIP. Review it before sharing.

[Diagnostics](docs/behavior/behavior-diagnostics.md) covers startup, configuration and graphics failures. [Report an issue](https://github.com/HenrikDK2/Stilra/issues) with hardware, commit, reproduction steps and relevant diagnostics.

## For developers

```sh
git clone https://github.com/HenrikDK2/Stilra.git
cd Stilra
nix develop
```

The [project tour](docs/README.md) connects the desktop, [design language](docs/architecture/design-language.md), session, frame and component architecture. [Development](docs/development/dev-shell.md) and [isolated journeys](docs/testing/journey.md) cover the build and test environment.

Agents start with [AGENTS.md](AGENTS.md). The [agent workflow](docs/development/agent-workflow.md) loads role-specific rules and the relevant design, behavior, and [coding style](docs/development/coding-style.md) before implementation.

## License

[PolyForm Noncommercial 1.0.0](LICENSE.md): use, modify and share for noncommercial purposes; commercial use is not permitted. Redistribute with the license terms (or their URL) and this required notice:

`Copyright (c) 2026 HenrikDK2 (https://github.com/HenrikDK2/Stilra)`
