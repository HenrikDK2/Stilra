# Configure Stilra with Nix

Add the Stilra flake as an input named `stilra`. Its `nixpkgs` input supports
`inputs.stilra.inputs.nixpkgs.follows = "nixpkgs";`.

The Stilra code uses the [PolyForm Noncommercial license](../LICENSE.md).
Direct flake builds allow Stilra packages. The modules use the consumer's
`pkgs`, so enable `nixpkgs.config.allowUnfree` there or allow only the Stilra
packages with a predicate.

```nix
{ lib, ... }:
{
  nixpkgs.config.allowUnfreePredicate = pkg: builtins.elem (lib.getName pkg) [
    "wm" "wallpaper" "wm-portal" "panel" "lock" "osd" "files" "screenshot" "desktop"
  ];
}
```

Set this policy where `pkgs` is imported. With Home Manager's `useGlobalPkgs`,
set it in NixOS. For packages outside the modules, add `inputs.stilra.overlays.default`
to your nixpkgs overlays and use `pkgs.stilraPackages`.

## Cursor theme

The compositor package brings in dark Sunity by alvatip as a separate
`sunity-cursors` package under GPL-3.0. It installs the upstream license and
README with the theme. The pinned upstream revision contains the editable
artwork, build scripts and cursor files. Keep the notices and provide access
to that source when redistributing the theme.
[Upstream source and license](https://github.com/alvatip/Sunity-cursors/tree/919a16a3aab85102f530e991db8cfeec2963cf98)

Both modules default to `Sunity-cursors` at 24 pixels. To choose another
installed theme or size, set `programs.stilra.cursor.theme` or
`programs.stilra.cursor.size`. The modules export `XCURSOR_THEME` and
`XCURSOR_SIZE` through their session variables. Outside the modules, set those
variables before starting Stilra. The Nix launchers add the bundled theme to
the default cursor search path. A nonempty `XCURSOR_PATH` selects your own
search path.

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
    components.portal = true;

    settings = {
      terminal._words = [ "${pkgs.foot}/bin/foot" "--title" "My terminal" ];
      outputs."DP-1" = { position = [ 0 0 ]; vrr = "auto"; };
      keybinds."Super+D" = null;
      _entries = [
        { name = "layout centered"; value.columns = [ "25%" "50%" "25%" ]; }
      ];
    };

    extraConfig = ''
      bell-flash = off
    '';
  };
}
```

`theme` maps shared color tokens to `#rrggbb` or `#rrggbbaa` strings.

Set `programs.stilra.settings.panel.dock = [ "thunderbird" "discord" "steam" ];`
to pin installed desktop entries in that order. The native equivalent is
`dock = thunderbird discord steam` inside the `panel` block. An empty Nix
list (native `dock = ""`) clears the pins. Use `"@default"` to select the
installed defaults.

Omit layout entries to use the output's [aspect-based default](behavior.md#config).
The first explicit layout entry sets the default for all outputs.

To start Thunderbird, Discord and Steam in fixed left-to-right tiles on
workspace 3, add these entries to `programs.stilra.settings._entries`, with
the layout first. Use the app IDs or X11 classes your installed apps report,
and ensure the commands are available on the session's PATH.

```nix
programs.stilra.settings._entries = [
  { name = "layout three-columns"; value.columns = [ 1 1 1 ]; }
  { name = "app thunderbird"; value = {
      start._words = [ "thunderbird" ];
      workspace = 3;
      silent = true;
      tile-slot = 1;
    };
  }
  { name = "app discord"; value = {
      start._words = [ "discord" ];
      workspace = 3;
      silent = true;
      tile-slot = 2;
    };
  }
  { name = "app steam"; value = {
      start._words = [ "steam" ];
      workspace = 3;
      silent = true;
      tile-slot = 3;
    };
  }
];
```

The commands start without delays. Each app can map while the other tiles
are empty. See the [native syntax and slot rules](behavior.md#config).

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
`programs.stilra.components.portal` is enabled. Portal selection uses the
Stilra desktop configuration, and D-Bus activation requires the Stilra session
marker. The modules install no global FileManager1 activation entry. Files
offers FileManager1 while running in Stilra, leaving other desktops to select
their own file manager. The compositor starts the panel, notifications,
credential agents and other companions inside Stilra. The desktop includes the
standalone `screenshot` package. Set `programs.stilra.components.screenshot`
to `false` to omit it. Both modules default to
installing all components. When importing both, set component toggles in both
profiles so the package set matches.

The greeter reads the shared `theme` colors from `/etc/stilra/config`.
Set `programs.stilra.installDefaults = true;` on NixOS to install validated
system-wide settings at `/etc/stilra/config`. A user's config takes precedence.
