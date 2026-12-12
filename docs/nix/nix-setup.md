# Overview
Add `stilra` input; optional `inputs.stilra.inputs.nixpkgs.follows = "nixpkgs"`. Modules use your `pkgs`; allow [noncommercial](../../LICENSE.md) packages (NixOS if `useGlobalPkgs`). Outside modules: `inputs.stilra.overlays.default`, `pkgs.stilraPackages`.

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

# Cursor theme
Bundled [`sunity-cursors`](https://github.com/alvatip/Sunity-cursors/tree/919a16a3aab85102f530e991db8cfeec2963cf98): GPL-3.0; keep license/notices/source availability. Default `Sunity-cursors`, 24 px; `programs.stilra.cursor.theme`/`size` (standalone `XCURSOR_THEME`/`XCURSOR_SIZE`). Nonempty `XCURSOR_PATH` replaces default roots, not bundled fallback.

# Home Manager
Import `inputs.stilra.homeManagerModules.stilra`. Keep `$XDG_CONFIG_HOME/stilra/config`; module validates/links `config.managed`. Edit managed settings in Nix. Switches reload; restart on management change ([precedence](../behavior/behavior-config.md#sources-and-precedence)).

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

- Typed examples: `output`, `outputs`, `keybinds`, `panel`, [`task-manager`](../behavior/behavior-surfaces.md#task-manager), `wallpaper`, `theme`. Unset: defaults; freeform: [native grammar](../behavior/behavior-config.md#syntax).
- Attrsets: blocks (named: `"app discord"`); attrset lists repeat; `_entries` keeps order/duplicates. Scalar lists: commas by default; `columns`, `dock`, `hide`: spaces ([serializer](../../nix/serialize.nix)). Booleans follow grammar; `null` omits except key maps (`none`).
- `_words` quotes argv, `_quote` text; `extraConfig` appends literal grammar. Hex theme colors; `panel.dock` pins desktop IDs, empty clears, `"@default"` restores defaults.
- Omit layouts for aspect default; first explicit wins. App `workspace`, `tile-slot`, `silent`, `start`: reserve/launch without waiting; distinct slots ([example](../../nix/config-example.nix)).
