# Stilra

**This project is for personal use, is unstable, and is written entirely by AI.**

Stilra is a tiling Wayland desktop for Linux, written in Rust. It includes a
compositor, launcher, panel, file manager and desktop utilities.

## Features

- Tile windows across ten workspaces, or float them freely.
- Run X11 apps through XWayland.
- Set shortcuts, app rules and display options in one plain-text file. Valid changes reload automatically.
- Switch HDR and capture or share your screen.
- Save a diagnostic ZIP with a single command.

## Requirements

- x86_64 Linux with Nix and flakes enabled.
- A local graphics session with Vulkan, from a GPU or Mesa's lavapipe software renderer.
- Live hardware currently supports one connected display.

See the [installation guide](docs/usage/install.md) for details.

## Quick start

```sh
nix profile install github:HenrikDK2/Stilra#desktop
```

Then run `stilra-session` from a local TTY. The [installation guide](docs/usage/install.md)
covers the display manager, terminal and lock-screen setup.

## Usage

- **Shortcuts:** see [shortcuts](docs/usage/shortcuts.md).
- **Settings:** edit `~/.config/stilra/config`. See [configuration](docs/usage/configuration.md).
- **Commands:** `stilra hdr`, `stilra shortcuts` and `stilra report` control a running desktop. See the [CLI reference](docs/usage/cli.md).

## Documentation

- [All documentation](docs/README.md): guides grouped by task, from installation to architecture.
- [Troubleshooting](docs/usage/troubleshooting.md): common problems and how to report them.

## Contributing

Read the [development guide](docs/development/README.md) before you change code. It covers
the development shell, checks and the contribution workflow.

## License

[PolyForm Noncommercial 1.0.0](LICENSE.md). Redistribute with the license terms
(or their URL) and this notice:

`Copyright (c) 2026 HenrikDK2 (https://github.com/HenrikDK2/Stilra)`
