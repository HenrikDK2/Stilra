# Nix configuration

## Flake input

Add Stilra to your flake:

```nix
inputs.stilra.url = "github:HenrikDK2/Stilra";
```

## Packages

The modules use your package set. Allow Stilra's [noncommercial packages](../../LICENSE.md):

```nix
{ lib, ... }:
{
  nixpkgs.config.allowUnfreePredicate = pkg: builtins.elem (lib.getName pkg) [
    "stilra-profile" "stilra-seek" "wm" "wallpaper" "wm-portal" "panel"
    "notifications" "lock" "osd" "files" "polkit" "desktop" "stilra-greeter"
    "screenshot" "image-viewer" "stilra-task-manager" "stilra-samba-admin"
    "stilra-share-guard"
  ];
}
```

With Home Manager's `useGlobalPkgs`, put this in the NixOS configuration.

## NixOS

Pass `inputs` through `specialArgs`.

```nix
{ inputs, ... }:
{
  imports = [ inputs.stilra.nixosModules.stilra ];
  programs.stilra.enable = true;
  services.displayManager.defaultSession = "stilra";
}
```

Rebuild and select **Stilra** at login. The module configures the session,
lock-screen PAM service and portals.

With `programs.nix-ld.enable = true;`, Stilra adds `libglvnd` to nix-ld
for applications loading `libEGL.so.1`, including NVForever Launcher.

Files includes `iproute2` for local addresses. The module enables GVfs and
supplies `wsdd` for on-demand Windows discovery. For mDNS, configure
`services.avahi`. See [sharing setup](samba.md) for `programs.stilra.sambaAdmin.enable`. Files reads exports
using `testparm` and `net usershare info`. See [network folders](files.md#network-shares).

Optional settings:

- `services.stilra.greeter.enable = true;` enables greetd and the
  [display keeper](display-handoff.md). greetd always restarts, so a crashed
  greeter returns to the login screen. `services.stilra.greeter.users` takes
  login names (letters, digits, `_`, `.`, `-`); anything else fails evaluation.
- `programs.stilra.installDefaults = true;` supplies system-wide defaults;
  personal settings take precedence.

With the panel and `services.zerotierone.enable` enabled, the module gives
`wheel` members read-only access to ZeroTier status, local device ID, network
names, IDs, membership and addresses through a system socket. Set
`programs.stilra.zerotierStatusGroup` to an existing group or `null` to
disable the socket. Rebuild and log in again after changing groups.
Joining still requires CLI access. Other devices: optional
[member directory](zerotier-directory.md) and [metrics](zerotier-names.md#nixos-metrics).

## Home Manager

Make `inputs` available through `extraSpecialArgs`:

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

Edit managed settings in Nix and apply the configuration. `programs.stilra.extraConfig`
accepts native config text; `programs.stilra.components` selects components.
Keep NixOS and Home Manager component choices consistent. Home Manager alone
requires separate [PAM setup](session.md#session-lock).

## Cursor and shortcuts

The default cursor is `Sunity-cursors` at 24 px. Change `programs.stilra.cursor.theme`
and `size`; an enabled `home.pointerCursor` takes precedence.
`programs.stilra.globalShortcuts` declares [registered app shortcuts](shortcuts.md#global-shortcuts).

See [options](../../nix/options.nix), [example](../../nix/config-example.nix) and [packages](../../nix/packages.nix).
