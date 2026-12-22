# Stilra

**This project is for personal use, is unstable, and is written entirely by AI.**

Stilra is a tiling Wayland desktop for Linux, written in Rust. Its compositor tiles windows across ten workspaces or floats them freely, runs X11 apps through XWayland and powers screens off when idle. HDR is converted on the GPU, and `stilra hdr auto` follows visible HDR windows. One config file reloads on save.

It comes with an animated lock screen and greeter, a launcher, animated notifications, an on-screen display, a polkit agent, a screenshot editor and a file manager. The panel adds network, ZeroTier, media and tray widgets, plus Samba folder sharing that pins trusted networks. `stilra report` saves a diagnostic ZIP.

## Try it

You need x86_64 Linux, Nix with flakes, and Vulkan (GPU or lavapipe). Live hardware supports one display.

```sh
nix profile install github:HenrikDK2/Stilra#desktop
```

Then run `stilra-session` from a local TTY. [Installation](docs/usage/install.md) covers display managers. Run `stilra config check` to validate settings and `stilra config default` to print defaults; see the [CLI reference](docs/usage/cli.md).

## Develop

```sh
git clone https://github.com/HenrikDK2/Stilra.git
cd Stilra
git submodule update --init -- .agent-harness
nix develop
```

Set up, check and test as in [development](docs/development/README.md). To record a performance profile on an installed desktop, run `stilra-profile start`, reproduce the problem, then `stilra-profile stop` ([profiling](docs/development/profiling.md), which also covers stress tests).

## More help

[CLI](docs/usage/cli.md) · [All documentation](docs/README.md) · [AI workflow](docs/agents/README.md).

## License

[PolyForm Noncommercial 1.0.0](LICENSE.md). Redistribute with the license terms (or their URL) and this notice:

`Copyright (c) 2026 HenrikDK2 (https://github.com/HenrikDK2/Stilra)`
