# Installation

Stilra supports x86_64 Linux. You need Nix with `nix-command` and flakes enabled,
a local graphics session, and Vulkan through a GPU or Mesa's lavapipe software renderer.
The live desktop currently supports one connected display.

## Install

```sh
nix profile install github:HenrikDK2/Stilra#desktop
```

From a local checkout, use `nix profile install .#desktop` instead.
Install Alacritty or Foot, or set your preferred terminal in the
[configuration](../behavior/behavior-config.md).

Start the desktop from a local TTY with `stilra-session`. On NixOS, enable the
[NixOS module](nix-nixos.md) to make **Stilra** available in your display manager.

## Nix configuration

Add Stilra to your flake inputs:

```nix
inputs.stilra.url = "github:HenrikDK2/Stilra";
```

- [NixOS](nix-nixos.md): session, system services and optional login screen.
- [Home Manager](nix-setup.md): personal settings, components and cursor theme.

The `desktop` package includes the desktop components. Individual packages and
component switches are listed in [packages.nix](../../nix/packages.nix) and
[options.nix](../../nix/options.nix).

## Before using the session

The lock screen needs the `stilra-lock` PAM service. NixOS configures it; on other
systems, [configure and test PAM](../behavior/behavior-session.md#session-lock) before locking.
Screen sharing needs session D-Bus, PipeWire, WirePlumber and xdg-desktop-portal
using Stilra's backend.

[CLI guide](../cli.md) · [Desktop shortcuts](../behavior/behavior-input.md)
