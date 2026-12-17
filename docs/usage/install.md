# Installation

Stilra supports x86_64 Linux. You need Nix with `nix-command` and flakes enabled,
a local graphics session, and Vulkan through a GPU or Mesa's lavapipe software
renderer. Live hardware currently supports one connected display.

## Install

```sh
nix profile install github:HenrikDK2/Stilra#desktop
```

From a checkout, use `nix profile install .#desktop`. Install Alacritty or Foot,
or select an installed terminal in your [configuration](configuration.md).

Start from a local TTY:

```sh
stilra-session
```

The [NixOS module](nix.md#nixos) adds **Stilra** to your display manager, and a
`stilra-wm` wrapper with `CAP_SYS_NICE` for a
[high-priority GPU queue](cli.md#renderer-selection-and-recovery), runnable by `users` only; the greeter never uses it. The [session VM test](../../nix/tests/session.nix) checks it never opens user Vulkan loader or Mesa files.
[Home Manager](nix.md#home-manager) manages personal settings and components.

## Before login

Configure and test [lock-screen authentication](session.md#session-lock) before
locking. Home Manager alone does not provide the required PAM service.
For screen sharing, check the [required session services](capture.md#screen-sharing).

Once running, see [desktop basics](desktop.md) and [shortcuts](shortcuts.md).
