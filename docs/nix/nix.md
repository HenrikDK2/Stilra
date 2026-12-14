# Configure Stilra with Nix

Nix with flakes supports installation on `x86_64-linux`; [system requirements](../../README.md#2-install-and-start).

## Install

| Source | Command |
| --- | --- |
| Default branch | `nix profile install github:HenrikDK2/Stilra#desktop` |
| Local checkout | `nix profile install .#desktop` |
| Development branch, may not build/run | `nix profile install github:HenrikDK2/Stilra/WIP#desktop` |

Flake input: `inputs.stilra.url = "github:HenrikDK2/Stilra";`, or `github:HenrikDK2/Stilra/WIP` for development.

## Personal settings

Import `inputs.stilra.homeManagerModules.stilra` and enable `programs.stilra.enable`. [Home Manager setup](nix-setup.md): licensing, cursors, managed settings and global shortcuts.

## NixOS

Import `inputs.stilra.nixosModules.stilra` and enable `programs.stilra.enable`. [NixOS integration](nix-nixos.md) installs the session, components and optional greetd greeter.

## Packages

Use `inputs.stilra.packages.x86_64-linux` or install individual flake attributes. [Package definitions](../../nix/packages.nix).

| Attribute | Provides |
| --- | --- |
| `desktop` | Complete desktop, including Seek |
| `wm` | Compositor/session, wallpaper, portal and profiler |
| `stilra-seek` | App/file launcher |
| `panel`, `notifications` | Panel and notification daemon |
| `files`, `image-viewer` | File manager and image viewer |
| `stilra-task-manager` | Process/resource monitor |
| `screenshot` | Screenshot editor |
| `lock`, `osd`, `polkit` | Lock, indicators/power menu, authentication |
| `greeter` | Graphical login screen |

Modules expose `programs.stilra.components` toggles. Runtime switches such as `panel = off`, `wallpaper = off` and `notifications = off` belong to the [shared config](../behavior/behavior-config.md).

The lock screen needs the `stilra-lock` PAM service. NixOS configures it; other installations must configure and test PAM with `pamtester` before using lock. Sharing needs session D-Bus, PipeWire, WirePlumber and xdg-desktop-portal using Stilra's backend. See [session behavior](../behavior/behavior-session.md) and [sharing](../behavior/behavior-capture.md#screen-sharing).
