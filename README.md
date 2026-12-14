# Stilra

A tiling Wayland desktop for Linux, written in Rust. Stilra brings together a
compositor, app launcher, panel, file manager and desktop utilities. Windows tile
across ten workspaces or float freely. X11 apps run through XWayland.

Built for personal use; contributions welcome.

> Early and unstable. The live desktop currently supports one connected display.

## Get started

You need x86_64 Linux, Nix with flakes enabled, and a Vulkan GPU or Mesa's lavapipe
software renderer. Install Alacritty or Foot for the default terminal shortcut.

```sh
nix profile install github:HenrikDK2/Stilra#desktop
```

Start from a local TTY:

```sh
stilra-session
```

For display-manager integration, Home Manager and lock-screen setup, see
[installation](docs/nix/nix.md).

## Use the desktop

`Mod` is Super by default, usually the Windows key.

| Shortcut | Action |
| --- | --- |
| Mod+Return / Mod+Space / Mod+E | Open terminal / launcher / Files |
| Mod+Arrow / Mod+Shift+Arrow | Focus / move a window |
| Mod+1–9, Mod+0 / Mod+W | Switch workspace / open overview |
| Mod+F / Mod+T | Toggle fullscreen / floating |
| Mod+Shift+E | Exit Stilra |

Edit `~/.config/stilra/config` to customize the desktop. Valid changes reload live.
Check your settings with `wm --check-config`; collect diagnostics with `stilra report`.

[CLI guide](docs/cli.md) · [Shortcuts](docs/behavior/behavior-input.md) ·
[Configuration](docs/behavior/behavior-config.md)

## Work on the project

```sh
git clone https://github.com/HenrikDK2/Stilra.git
cd Stilra
nix develop
just build-dev
just verdict
```

Use `just --list` to see available commands. The [development guide](docs/development/dev-shell.md)
covers the edit, build and test workflow; the [docs](docs/README.md) link the remaining guides.

Agents start with [AGENTS.md](AGENTS.md) and the [agent workflow](docs/development/agent-workflow.md).

## License

[PolyForm Noncommercial 1.0.0](LICENSE.md). Redistribute with the license terms
(or their URL) and the required notice:

`Copyright (c) 2026 HenrikDK2 (https://github.com/HenrikDK2/Stilra)`
