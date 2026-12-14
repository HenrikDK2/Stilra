# Stilra

A tiling Wayland desktop for Linux, written in Rust. It includes a compositor,
launcher, panel, file manager and desktop utilities. Windows tile across ten
workspaces or float freely; X11 apps run through XWayland.

> Early and unstable. The live desktop currently supports one connected display.

## Start

You need x86_64 Linux, Nix with flakes, and a Vulkan GPU or Mesa's lavapipe renderer.

```sh
nix profile install github:HenrikDK2/Stilra#desktop
```

Then run `stilra-session` from a local TTY. Read [installation](docs/usage/install.md)
for display-manager, terminal and lock-screen setup.

## Guides

- [Use the CLI](docs/usage/cli.md) — configuration checks, desktop controls and reports.
- [Work on Stilra](docs/development/README.md) — setup, build and test commands.
- [Browse the docs](docs/README.md) — desktop features and project reference.

Contributions are welcome. Follow the [documentation rules](docs/development/documentation.md)
when editing docs. Agents start with [AGENTS.md](AGENTS.md); AI instructions live in [docs/agents](docs/agents/README.md).

## License

[PolyForm Noncommercial 1.0.0](LICENSE.md). Redistribute with the license terms
(or their URL) and this notice:

`Copyright (c) 2026 HenrikDK2 (https://github.com/HenrikDK2/Stilra)`
