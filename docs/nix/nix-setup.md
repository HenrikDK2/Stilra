# Home Manager and Nix settings

## Overview

[Add the Stilra flake input](nix.md#nix-configuration). The modules use your package
set, so allow Stilra's [noncommercial packages](../../LICENSE.md) in that set:

```nix
{ lib, ... }:
{
  nixpkgs.config.allowUnfreePredicate = pkg: builtins.elem (lib.getName pkg) [
    "stilra-profile" "stilra-seek" "wm" "wallpaper" "wm-portal" "panel"
    "notifications" "lock" "osd" "files" "polkit" "desktop" "stilra-greeter"
    "screenshot" "image-viewer" "stilra-task-manager"
  ];
}
```

With Home Manager's `useGlobalPkgs`, put this setting in your NixOS configuration.

## Home Manager

Import the module and enable Stilra in your Home Manager configuration
(`inputs` must be available to the module, for example through `extraSpecialArgs`):

```nix
{ inputs, pkgs, ... }:
{
  imports = [ inputs.stilra.homeManagerModules.stilra ];
  programs.stilra = {
    enable = true;
    settings.terminal = "${pkgs.foot}/bin/foot";
    cursor.size = 24;
  };
}
```

Edit managed settings in Nix and apply your Home Manager configuration. Use
`programs.stilra.extraConfig` for native config text, and
`programs.stilra.components` to choose desktop components.

See the [config example](../../nix/config-example.nix) and
[module options](../../nix/options.nix) when you need more settings.
Home Manager alone does not configure the system's lock-screen PAM service;
see [installation](nix.md#before-using-the-session).

## Cursor theme

The default is `Sunity-cursors` at 24 px. Set `programs.stilra.cursor.theme` and
`size` to change it. An enabled Home Manager `home.pointerCursor` takes precedence.

## Global shortcuts

Run `stilra shortcuts` to find registered app and action IDs. Manage them with
`stilra shortcuts manage APP`, or declare them through
`programs.stilra.globalShortcuts` in [the module options](../../nix/options.nix).
The app must register an action before Stilra can bind it.

[NixOS setup](nix-nixos.md) · [Configuration](../behavior/behavior-config.md)
