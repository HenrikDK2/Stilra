# Overview
Add `stilra` input; optional `inputs.stilra.inputs.nixpkgs.follows = "nixpkgs"`. Modules use your `pkgs`; allow [noncommercially licensed](../../LICENSE.md) Stilra packages in unfree policy (NixOS if `useGlobalPkgs`). Outside modules: `inputs.stilra.overlays.default`, `pkgs.stilraPackages`.

```nix
{ lib, ... }:
{
  nixpkgs.config.allowUnfreePredicate = pkg: builtins.elem (lib.getName pkg) [
    "wm" "wallpaper" "wm-portal" "panel" "lock" "osd" "files" "screenshot" "desktop"
  ];
}
```

# Cursor theme
Bundled `sunity-cursors`: GPL-3.0, keep license/notices/source availability. [Pinned upstream](https://github.com/alvatip/Sunity-cursors/tree/919a16a3aab85102f530e991db8cfeec2963cf98). Default `Sunity-cursors`, 24 px; `programs.stilra.cursor.theme`/`size`; outside modules `XCURSOR_THEME`/`XCURSOR_SIZE`. Nonempty `XCURSOR_PATH` overrides search path.

# Home Manager
Import `inputs.stilra.homeManagerModules.stilra`. Before first switch, move unmanaged `$XDG_CONFIG_HOME/stilra/config` aside. Module validates/links config; later switches reload. Edit managed settings in Nix.

```nix
{ pkgs, ... }:
{
  programs.stilra = {
    enable = true;
    components.portal = true;

    settings = {
      task-manager.initial-view = "all";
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

- Typed `output`, `outputs`, `keybinds`, `panel`, [`task-manager`](../behavior/behavior-surfaces.md#task-manager), `wallpaper`, `theme`; freeform settings follow [native grammar](../behavior/behavior-config.md#syntax). Unset values inherit defaults.
- Attrsets form blocks; named headers use `"app discord"`; attrset lists repeat blocks; `_entries` keeps order/duplicate names. Scalar lists use commas except `columns`, `dock`, `hide` (spaces). Booleans follow grammar; `null` omits except key maps (`none`).
- `_words` quotes argv, `_quote` quotes text; `extraConfig` appends literal grammar. Hex theme colors; `panel.dock` pins desktop IDs, empty clears, `"@default"` restores defaults.
- Omit layouts for aspect-based default; first explicit layout wins. App `workspace`, `tile-slot`, `silent`, `start` reserve and launch without waiting. Example `_entries` item: `{ name = "app thunderbird"; value = { start._words = [ "thunderbird" ]; workspace = 3; silent = true; tile-slot = 1; }; }`. Repeat with distinct tile slots.
