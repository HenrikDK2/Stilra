# Nix setup

## Overview

[Add the flake input](nix.md#install); optionally set `inputs.stilra.inputs.nixpkgs.follows = "nixpkgs"`. Modules use your `pkgs`. Outside modules, use `inputs.stilra.overlays.default` and `pkgs.stilraPackages`.

Allow the [noncommercial packages](../../LICENSE.md) in the consuming package set; with Home Manager `useGlobalPkgs`, configure this on NixOS:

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

## Cursor theme

Bundled [Sunity cursors](../../nix/sunity-cursors.nix) default to `Sunity-cursors`, 24 px. Set `programs.stilra.cursor.theme`/`size`, or standalone `XCURSOR_THEME`/`XCURSOR_SIZE`. A nonempty `XCURSOR_PATH` replaces normal search roots; the bundled fallback remains. Home Manager's enabled `home.pointerCursor` owns the cursor environment instead.

Sunity is GPL-3.0: retain license, notices and source availability. The package pins [this upstream revision](https://github.com/alvatip/Sunity-cursors/tree/919a16a3aab85102f530e991db8cfeec2963cf98).

## Home Manager

Import `inputs.stilra.homeManagerModules.stilra`. The module validates/links `config.managed` alongside personal `$XDG_CONFIG_HOME/stilra/config`. Managed settings come from Nix and reload; management-mode changes need a restart ([precedence](../behavior/behavior-config.md#sources-and-precedence)).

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

| Nix value | Native config ([serializer](../../nix/serialize.nix)) |
| --- | --- |
| Attrset; e.g. `"app discord"` | Block; lists of attrsets repeat blocks; `_entries` preserves order/duplicates. |
| Scalar list | Commas by default; `columns`, `dock`, `hide` use spaces. |
| Boolean / `null` | Grammar-specific boolean; null omits a setting except key maps, where it means `none`. |
| `_words` / `_quote` / `extraConfig` | Quoted argv / quoted text / appended literal grammar. |
| Theme / `panel.dock` | Hex colors / desktop IDs; empty dock clears, `"@default"` restores defaults. |

Typed blocks: `output`, `outputs`, `keybinds`, `panel`, [task-manager](../behavior/behavior-surfaces.md#task-manager), `wallpaper`, `theme`. Unset values use defaults; freeform follows [native syntax](../behavior/behavior-config.md#syntax). Layout defaults follow aspect; first explicit layout wins. App `workspace`, `tile-slot`, `silent`, `start` reserve distinct slots/launch without waiting ([example](../../nix/config-example.nix)).

## Global shortcuts

Both modules accept `programs.stilra.globalShortcuts.<app ID>.<shortcut ID>`. Find IDs with `stilra shortcuts` after the app registers actions; names below are examples.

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

| Declaration | Accepted chord |
| --- | --- |
| Mouse4 + `ignoreAdditionalModifiers` | Any modifiers. Required modifiers, if supplied, still apply; `allowedModifiers` must be empty. |
| Ctrl required; Alt/Shift allowed | Ctrl+Mouse5, optionally Alt and/or Shift; Super rejected. |
| Bare Mouse5 | No modifiers. Use only `requiredModifiers` for an exact modified chord. |

Modifier names must be distinct: Ctrl, Alt, Shift, Super. Keys accept Mouse4/Mouse5, evdev `BTN_*`, or XKB names. NixOS writes `/etc/stilra/global-shortcuts`; Home Manager overrides matching IDs in `$XDG_CONFIG_HOME/stilra/global-shortcuts`. Fields are tab-separated app ID, action ID, trigger, with optional fourth `keyboard-recorder`. Nix and the [shortcut editor](../behavior/behavior-capture.md#global-shortcuts) use triggers such as `ANY+BTN_SIDE` and `CTRL+?ALT+?SHIFT+BTN_EXTRA` (Super → LOGO).

A declaration preapproves the app/action/key/required-modifier combination and permitted extra modifiers. Different keys, required modifiers or explicit modifier policies need separate approval. The portal skips its prompt only when every request is covered by config or a remembered grant; reserved/conflicting triggers remain unavailable. After a portal upgrade, log out/in. Later changes apply at the next bind, usually an app restart.

### Keyboard-only recorders

Keep the physical button in the declaration and list the Wayland app once:

```nix
programs.stilra = {
  keyboardOnlyRecorders = [ "discord" ];
  globalShortcuts.discord.discord-push-to-mute = {
    key = "Mouse5";
    ignoreAdditionalModifiers = true;
  };
};
```

Over a focused listed app, Mouse4/Mouse5 send F13/F14 throughout the window; the recorder may show unknown key names. Matching grants accept those aliases and bind physical Mouse4/Mouse5 globally. Real F13/F14 are indistinguishable from translations; Page Down still needs approval. Other apps retain native input.

If a global binding consumes the button, release it with `stilra shortcuts manage discord`, record Mouse5, then close Discord settings so it registers the action. Verify with `stilra shortcuts`: a declaration cannot create an action.
