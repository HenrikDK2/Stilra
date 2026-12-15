{ nixpkgs, pkgs, system, module, packages }:
let
  evaluate = enabled: extra: (nixpkgs.lib.nixosSystem {
    inherit system;
    modules = [
      module
      {
        nixpkgs.overlays = [ (_: _: { stilraPackages = packages; }) ];
        system.stateVersion = "26.05";
        services.stilra.greeter.enable = enabled;
      }
      extra
    ];
  }).config;
  enabled = evaluate true { services.stilra.greeter.users = [ "alice" "bob" ]; };
  sddm = evaluate false {
    programs.stilra.enable = true;
    programs.nix-ld.enable = true;
    programs.nix-ld.libraries = [ pkgs.wayland ];
    services.displayManager.sddm.enable = true;
    services.xserver.xkb.layout = "dk";
  };
  gdm = evaluate false {
    programs.stilra.enable = true;
    services.displayManager.gdm.enable = true;
  };
  withoutStilra = evaluate false { programs.nix-ld.enable = true; };
  command = builtins.unsafeDiscardStringContext enabled.services.greetd.settings.default_session.command;
  contains = needle: pkgs.lib.hasInfix (builtins.unsafeDiscardStringContext needle) command;
in
assert enabled.services.greetd.enable;
assert enabled.services.greetd.settings.default_session.user == "greeter";
# greetd already runs the command as `exec <command>` under sh; a second exec fails.
assert !(pkgs.lib.hasPrefix "exec " command);
assert contains "${pkgs.systemd}/bin/systemd-cat";
assert contains "--identifier=stilra-greeter";
assert enabled.services.displayManager.defaultSession == "stilra";
assert builtins.elem "stilra" enabled.services.displayManager.sessionData.sessionNames;
assert contains "${packages.compositor}/bin/wm";
assert contains "--greeter";
assert contains "${packages.greeter}/bin/stilra-greeter";
assert contains "STILRA_GREETER_USERS=alice bob";
assert contains "XDG_STATE_HOME=/var/lib/stilra-greeter";
assert contains "XDG_CACHE_HOME=/var/lib/stilra-greeter/cache";
assert contains "STILRA_LOG_DIR=/var/lib/stilra-greeter/logs";
assert builtins.elem "d /var/lib/stilra-greeter/cache 0700 greeter greeter -" enabled.systemd.tmpfiles.rules;
assert builtins.elem "d /var/lib/stilra-greeter/logs 0700 greeter greeter -" enabled.systemd.tmpfiles.rules;
assert builtins.elem "d /var/lib/stilra-greeter 0700 greeter greeter -" enabled.systemd.tmpfiles.rules;
assert sddm.services.displayManager.sddm.enable && !sddm.services.greetd.enable;
assert gdm.services.displayManager.gdm.enable && !gdm.services.greetd.enable;
assert sddm.services.displayManager.defaultSession == null;
assert sddm.environment.sessionVariables.XKB_DEFAULT_LAYOUT == "dk";
assert gdm.services.displayManager.defaultSession == null;
# Preserve nix-ld's stock libraries and the host's additions alongside EGL.
assert builtins.all (pkg: builtins.elem pkg sddm.programs.nix-ld.libraries)
  [ pkgs.openssl pkgs.wayland pkgs.libglvnd ];
assert !gdm.programs.nix-ld.enable;
assert !(builtins.elem pkgs.libglvnd gdm.programs.nix-ld.libraries);
assert !(builtins.elem pkgs.libglvnd withoutStilra.programs.nix-ld.libraries);
pkgs.runCommand "stilra-greeter-module-check" {} "touch $out"
