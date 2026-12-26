# Nix configuration

## Flake input

Add Stilra to your flake:

```nix
inputs.stilra.url = "github:HenrikDK2/Stilra";
```

## Packages

Rust components include the license and required notice under `share/licenses/`.

The modules use your package set. Allow Stilra's [noncommercial packages](../../LICENSE.md):

```nix
{ lib, ... }:
{
  nixpkgs.config.allowUnfreePredicate = pkg: builtins.elem (lib.getName pkg) [
    "stilra-profile" "stilra-seek" "stilra-wm" "stilra-wallpaper" "stilra-portal"
    "stilra-panel" "stilra-notifications" "stilra-lock" "stilra-osd" "stilra-files"
    "stilra-polkit" "stilra-vmtest" "desktop" "stilra-greeter" "stilra-screenshot"
    "stilra-image-viewer" "stilra-task-manager" "stilra-samba-admin"
    "stilra-share-guard" "stilra-zerotier-import"
  ];
}
```

With Home Manager's `useGlobalPkgs`, put this in NixOS configuration.
Builds check `Cargo.lock` against its pin in [audited hashes](../../nix/lib/audited-hashes.nix).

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

Files includes `iproute2` and `ffprobe`; the viewer falls back to Zenity without Files. Files-only Home Manager routes other portals to KDE/GTK. Files ships `wm-mimeapps.list`, its Stilra-only folder default.

NixOS provides GVfs and `wsdd` on guarded interfaces. For mDNS, configure `services.avahi`.

[Sharing](samba.md) covers `programs.stilra.sambaAdmin.enable`; see [network folders](files.md#network-shares). Files reads exports using `testparm` and `net usershare info`. [Sharing VM](../../nix/tests/share.nix) checks encryption, owner views, connectivity, post-disconnect idleness and quota-denied disk reporting.

Optional settings:

- `services.stilra.greeter.enable = true;` enables greetd and the
  [display keeper](display-handoff.md) ([greeter](greeter.md)).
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

Edit managed settings in Nix. `programs.stilra.extraConfig`
accepts native config text; `programs.stilra.components` selects components.
Keep NixOS and Home Manager components consistent. Home Manager alone needs [PAM setup](session.md#session-lock).

Tune: `lib.overlayWith { extraRustflags = "-C target-cpu=x86-64-v3"; extraCFlags = "-march=x86-64-v3"; }`.

## Cursor and shortcuts

Default cursor `Sunity-cursors`, 24 px; change `programs.stilra.cursor.theme` and `size`. `home.pointerCursor` takes precedence.
`programs.stilra.globalShortcuts` declares [registered app shortcuts](shortcuts.md#global-shortcuts).

See [options](../../nix/modules/options.nix), [example](../../nix/checks/config-example.nix) and [packages](../../nix/packages.nix).
