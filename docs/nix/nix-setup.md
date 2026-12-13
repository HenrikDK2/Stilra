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

# Global shortcuts

Home Manager and NixOS support `programs.stilra.globalShortcuts.<app ID>.<shortcut ID>`. Use the IDs from `stilra shortcuts` after the app registers its actions. These IDs are examples.

```nix
programs.stilra = {
  enable = true;
  globalShortcuts.discord = {
    push-to-talk = {
      key = "Mouse4";
      ignoreAdditionalModifiers = true;
    };
    mute = {
      key = "Mouse5";
      requiredModifiers = [ "Ctrl" ];
      allowedModifiers = [ "Alt" "Shift" ];
    };
    deafen.key = "Mouse5";
  };
};
```

Here Mouse 4 works with every combination. Ctrl+Mouse 5 permits Alt and Shift individually or together, and rejects Super. Bare Mouse 5 requires no modifiers. Use only `requiredModifiers` for an exact chord. `ignoreAdditionalModifiers` preserves required modifiers and replaces the allowed list. Use distinct names from Ctrl, Alt, Shift and Super. Keys accept Mouse4, Mouse5, evdev BTN_* or XKB names.

NixOS writes `/etc/stilra/global-shortcuts`. Home Manager overrides matching IDs in `$XDG_CONFIG_HOME/stilra/global-shortcuts`. Each line contains app ID, shortcut ID and trigger separated by tabs. The [editor](../behavior/behavior-capture.md#screen-sharing) and Nix use the same triggers, e.g. `ANY+BTN_SIDE` or `CTRL+?ALT+?SHIFT+BTN_EXTRA` (Super is LOGO).

After upgrading the portal, log out and back in. Later configuration changes take effect on the next bind, such as when you restart the app. Declaring a trigger grants global access to that exact app and action when the app registers it. The portal skips the prompt when every requested action is configured or remembered. Other requests still prompt. Reserved or conflicting triggers remain unavailable. A declaration alone creates no action and writes no remembered grant.

For Discord Push to Mute, use `programs.stilra.globalShortcuts.discord.discord-push-to-mute = { key = "Mouse5"; ignoreAdditionalModifiers = true; };` if that ID appears in `stilra shortcuts`. If Discord only accepts keyboard input in its recorder, create the action with an unused key combination and leave the action enabled. Stilra supplies the configured Mouse 5 trigger instead of the suggested keys. Test outside Discord settings. A global binding consumes both button events.

GUI edits affect the current binding. The configuration wins again on the next bind. To permanently free the button, remove the declaration, switch, restart the app and remove any remembered trigger with `stilra shortcuts manage APP`.
