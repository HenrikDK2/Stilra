# Overview
Add `stilra` flake input; optionally set `inputs.stilra.inputs.nixpkgs.follows = "nixpkgs"`. Modules use consumer `pkgs`; allow Stilra's [noncommercially licensed](../../LICENSE.md) packages in its unfree policy (NixOS when `useGlobalPkgs`). Use `inputs.stilra.overlays.default` and `pkgs.stilraPackages` outside modules.

```nix
{ lib, ... }:
{
  nixpkgs.config.allowUnfreePredicate = pkg: builtins.elem (lib.getName pkg) [
    "wm" "wallpaper" "wm-portal" "panel" "lock" "osd" "files" "screenshot" "desktop"
  ];
}
```

# Cursor theme
Bundled `sunity-cursors` is GPL-3.0; retain license/notices and source availability. [Pinned upstream](https://github.com/alvatip/Sunity-cursors/tree/919a16a3aab85102f530e991db8cfeec2963cf98). Default `Sunity-cursors`, 24 px; set `programs.stilra.cursor.theme`/`size` or `XCURSOR_THEME`/`XCURSOR_SIZE` outside modules. Nonempty `XCURSOR_PATH` overrides search path.

# Home Manager
Import `inputs.stilra.homeManagerModules.stilra`. Move aside unmanaged `$XDG_CONFIG_HOME/stilra/config` before first switch. Module validates and links config; later switches reload it. Edit managed settings in Nix.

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

- Typed `output`, `outputs`, `keybinds`, `panel`, `wallpaper`, `theme`; freeform settings follow [native grammar](../behavior/behavior-config.md#syntax). Unset values inherit defaults.
- Attrsets form blocks; named headers use `"app discord"`; lists of attrsets repeat blocks; `_entries` preserves order/duplicate names. Scalar lists comma-separated except `columns`, `dock`, `hide` (spaces). Booleans follow grammar; `null` omits except key maps (`none`).
- `_words` quotes argv, `_quote` quotes text; `extraConfig` appends literal grammar. Theme colors use hex; `panel.dock` list pins desktop IDs, empty clears, `"@default"` restores defaults.
- Omit layouts for aspect-based default; first explicit layout wins. App `workspace`, `tile-slot`, `silent`, `start` reserve and launch without waiting. Example:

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
