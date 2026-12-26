# Evaluates the whole system closure (no build) with the desktop, greeter, ZeroTier directory, file sharing,
# samba and wsdd included. A module that reads a missing option fails here, not on the owner's host.
{ nixpkgs, pkgs, system, module, packages }:
let
  toplevel = (nixpkgs.lib.nixosSystem {
    inherit system;
    modules = [
      module
      {
        nixpkgs.overlays = [ (_: _: { stilraPackages = packages; }) ];
        system.stateVersion = "26.05";
        boot.loader.grub.enable = false;
        fileSystems."/" = { device = "none"; fsType = "tmpfs"; };
        programs.stilra = { enable = true; installDefaults = true; sambaAdmin.enable = true; };
        services.stilra.greeter.enable = true;
        services.zerotierone.enable = true;
        programs.stilra.zerotierDirectory = {
          group = "wheel";
          networks."0123456789abcdef" = "manual";
        };
        networking.networkmanager.enable = true;
        networking.nftables.enable = true;
        services.samba = { enable = true; nmbd.enable = false; winbindd.enable = false; };
        services.samba-wsdd.enable = true;
        users.users.alice.isNormalUser = true;
      }
    ];
  }).config.system.build.toplevel;
in
# The drvPath string is forced when this derivation is evaluated; the context is dropped so
# nothing is built.
pkgs.runCommand "stilra-toplevel-eval-check" { } ''
  echo ${builtins.unsafeDiscardStringContext toplevel.drvPath} > $out
''
