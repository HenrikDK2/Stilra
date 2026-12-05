# Configure Stilra with Nix

Add the Stilra flake as an input named `stilra`. Its `nixpkgs` input supports
`inputs.stilra.inputs.nixpkgs.follows = "nixpkgs";`.

The flake packages use the [PolyForm Noncommercial license](../LICENSE.md).
Direct flake builds allow Stilra packages. The modules use the consumer's
`pkgs`, so enable `nixpkgs.config.allowUnfree` there or allow only the Stilra
packages with a predicate.

```nix
{ lib, ... }:
{
  nixpkgs.config.allowUnfreePredicate = pkg: builtins.elem (lib.getName pkg) [
    "wm" "wallpaper" "wm-portal" "panel" "lock" "osd" "files" "desktop"
  ];
}
```

Set this policy where `pkgs` is imported. With Home Manager's `useGlobalPkgs`,
set it in NixOS. For packages outside the modules, add `inputs.stilra.overlays.default`
to your nixpkgs overlays and use `pkgs.stilraPackages`.

## Home Manager

Import `inputs.stilra.homeManagerModules.stilra` in your Home Manager
configuration. The module builds and validates the file before linking it at
`$XDG_CONFIG_HOME/stilra/config`. Move an existing unmanaged file out of that
path before the first switch. Later switches replace the link and wm reloads it
while running. Make changes in Nix when using a managed config.

```nix
{ pkgs, ... }:
{
  programs.stilra = {
    enable = true;
    components = {
      panel = true;
      files = true;
      wallpaper = true;
      osd = true;
      lock = true;
      portal = true;
    };

    settings = {
      terminal._words = [ "${pkgs.foot}/bin/foot" "--title" "My terminal" ];
      launcher = "${pkgs.wofi}/bin/wofi --show drun";
      allow-tearing = true;
      focus-follows-mouse = true;
      keyboard-layouts = [ "us" "de" ];
      output = { scale = 1.25; reference-white = 203; };
      outputs = {
        "DP-1" = { position = [ 0 0 ]; vrr = "auto"; };
        "HDMI-A-1" = { enabled = false; };
      };
      keybinds = {
        "Super+Return" = "terminal";
        "Super+D" = null;
      };
      panel = { clock = "24h"; dock = [ "foot" "firefox" "files" ]; };
      wallpaper = { mode = "solid"; color = "#1e1e2e"; };
      theme.accent = "#f5a524";
      gaps = { inner = 8; outer = 12; };
      window.opacity = "100%";
      animations = { enabled = true; open = "ease-out 160ms"; };
      idle = { dim = "4m"; lock = "5m"; screen-off = "10m"; suspend = "off"; };
      gestures.swipe-3-left = "layout next";
      files = {
        view = "grid";
        compress-level.zip = 6;
        devices = { hide = [ "/boot" "/efi" ]; show-unmounted = true; };
        keys."Ctrl+D" = "none";
      };
      screenshare = {
        direct = "ask";
        "exclude password-managers" = {};
        exclude = [
          { app-id = "org.keepassxc.*"; mode = "blur"; }
          { title._quote = "*# draft*"; }
        ];
      };
      _entries = [
        { name = "layout centered"; value = {
            columns = [ "25%" "50%" "25%" ];
            fill = [ "middle" "left" "right" ];
            gaps.inner = 4;
          };
        }
        { name = "layout stack"; value.columns = [ 1 ]; }
        { name = "input *touchpad*"; value.tap = true; }
        { name = "app discord"; value = { workspace = 3; silent = true; }; }
      ];
    };

    extraConfig = ''
      bell-flash = off
    '';
  };
}
```

`theme` maps shared color tokens to `#rrggbb` or `#rrggbbaa` strings.

`output`, `outputs`, `keybinds`, `panel`, `wallpaper` and `theme` have
typed options. Unset fields inherit the Stilra defaults. The freeform settings
use the names and values from [the config grammar](behavior.md#config).

- Attrsets form blocks. Use a header like `"app discord"` for a named block.
  Lists of attrsets repeat a block. Use `_entries` to preserve order or emit
  both a setting and a block with the same name.
- Scalar lists use commas. `columns`, `dock` and `hide` use spaces. Booleans
  use `yes/no` or `on/off` according to the setting. Use literal enum values
  such as `"off"` where a field also takes durations.
- Strings are literal Stilra values. Use `{ _words = [ "program" "argument with spaces" ]; }`
  for command arguments and `{ _quote = "…"; }` in grammar positions that
  accept quoted text. `null` omits a setting except in key maps, where it
  emits `none`. Use `"none"` for that literal elsewhere.
- `extraConfig` appends literal grammar. wm's read-only validator uses its
  normal diagnostics, including its warning policy for component-owned keys.

## NixOS

Import `inputs.stilra.nixosModules.stilra` in the NixOS configuration.

```nix
{
  programs.stilra.enable = true;
  services.displayManager.defaultSession = "stilra";
}
```

The module installs the Stilra Wayland session and registers the portal when
`programs.stilra.components.portal` is enabled. Both modules default to
installing all components. When importing both, set component toggles in both
profiles so the package set matches.

The greeter reads the shared `theme` colors from `/etc/stilra/config`.
Set `programs.stilra.installDefaults = true;` on NixOS to install validated
system-wide settings at `/etc/stilra/config`. A user's config takes precedence.
