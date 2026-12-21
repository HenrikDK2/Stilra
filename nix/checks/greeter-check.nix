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
  enabled = evaluate true {
    services.stilra.greeter.users = [ "alice" "bob" ];
    services.xserver.xkb = { layout = "us,dk"; variant = "dvorak,"; };
  };
  bridge = evaluate true {
    services.stilra.greeter.displayKeeper.renderNode = "/dev/dri/renderD129";
  };
  optOut = evaluate true { services.stilra.greeter.displayKeeper.enable = false; };
  luks = { boot.initrd.luks.devices.root.device = "/dev/disk/by-uuid/0"; };
  locked = evaluate true luks;
  lockedOptIn = evaluate true (luks // { services.stilra.greeter.displayKeeper.enable = true; });
  zfs = evaluate true { boot.supportedFilesystems.zfs = true; networking.hostId = "00000000"; };
  zfsKeysOff = evaluate true {
    boot.supportedFilesystems.zfs = true;
    networking.hostId = "00000000";
    boot.zfs.requestEncryptionCredentials = false;
  };
  bcachefs = evaluate true { boot.initrd.supportedFilesystems.bcachefs = true; };
  fbcon = "fbcon=vc:2-63";
  keeps = system: system.services.stilra.greeter.displayKeeper.enable;
  # The keeper adds exactly one kernel parameter and nothing else.
  consoleOnly = system: builtins.filter (p: p == fbcon) system.boot.kernelParams == [ fbcon ]
    && builtins.filter (p: p != fbcon) system.boot.kernelParams == optOut.boot.kernelParams;
  untouched = system: !(keeps system) && !(builtins.elem fbcon system.boot.kernelParams)
    && !(system.systemd.services ? stilra-display-keeper);
  keeper = bridge.systemd.services.stilra-display-keeper;
  service = keeper.serviceConfig;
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
  evaluates = extra: (builtins.tryEval (builtins.deepSeq
    (evaluate true extra).services.stilra.greeter.users true)).success;
  command = builtins.unsafeDiscardStringContext enabled.services.greetd.settings.default_session.command;
  contains = needle: pkgs.lib.hasInfix (builtins.unsafeDiscardStringContext needle) command;
  wrapper = enabled.security.wrappers.stilra-wm;
  capable = system: builtins.attrNames
    (pkgs.lib.filterAttrs (_: w: (w.capabilities or "") != "") system.security.wrappers);
  # nixpkgs' own wrappers for what the greeter enables (gnome-keyring's cap_ipc_lock).
  baseline = evaluate false { services.gnome.gnome-keyring.enable = true; };
in
# Only the session compositor gains a capability, and only CAP_SYS_NICE, never setuid.
assert pkgs.lib.subtractLists (capable baseline) (capable enabled) == [ "stilra-wm" ];
assert wrapper.capabilities == "cap_sys_nice+p" && !wrapper.setuid && !wrapper.setgid;
assert wrapper.owner == "root" && wrapper.group == "users" && wrapper.permissions == "u+rx,g+x";
assert builtins.unsafeDiscardStringContext wrapper.source
  == "${builtins.unsafeDiscardStringContext packages.compositor}/bin/.stilra-wm-wrapped";
# The greeter compositor keeps the store path; file capabilities need NoNewPrivileges off.
assert !(contains "/run/wrappers");
assert !(enabled.systemd.services.greetd.serviceConfig.NoNewPrivileges or false);
assert keeps enabled && consoleOnly enabled && contains "STILRA_GREETER_HANDOFF=1";
assert enabled.systemd.services ? stilra-display-keeper;
assert untouched optOut && !(optOut.users.users ? stilra-display-keeper);
assert !pkgs.lib.hasInfix "STILRA_GREETER_HANDOFF"
  (builtins.unsafeDiscardStringContext optOut.services.greetd.settings.default_session.command);
assert untouched locked && untouched zfs && untouched bcachefs;
assert keeps lockedOptIn && consoleOnly lockedOptIn;
assert keeps zfsKeysOff && builtins.elem fbcon zfsKeysOff.boot.kernelParams;
assert untouched sddm && untouched gdm && untouched withoutStilra;
assert enabled.services.stilra.greeter.displayKeeper.renderNode == "/dev/dri/renderD128";
assert bridge.users.users.stilra-display-keeper.isSystemUser;
assert bridge.users.users.greeter.isSystemUser && bridge.users.users.greeter.group == service.Group;
assert bridge.services.greetd.settings.default_session.user == "greeter";
assert consoleOnly bridge;
assert builtins.elem "greetd.service" keeper.before;
assert builtins.elem "greetd.service" keeper.wantedBy;
assert service.ExecStart == "${packages.compositor}/bin/stilra-wm --display-keeper";
assert service.User == "stilra-display-keeper" && service.Group == "greeter";
assert service.SupplementaryGroups == [ "render" ];
assert service.RuntimeDirectory == service.User && service.RuntimeDirectoryMode == "0755";
assert service.UMask == "0027" && service.NoNewPrivileges && service.CapabilityBoundingSet == "";
assert service.RestrictAddressFamilies == [ "AF_UNIX" ];
assert service.DevicePolicy == "closed" && service.DeviceAllow == [ "/dev/dri/renderD129 r" ];
assert enabled.services.greetd.enable;
# A crashed greeter must return: nixpkgs defaults to on-success and getty@tty1 is disabled.
assert enabled.systemd.services.greetd.serviceConfig.Restart == "always";
assert enabled.systemd.services.greetd.unitConfig.StartLimitIntervalSec == 0;
assert enabled.services.greetd.settings.default_session.user == "greeter";
# greetd already runs the command as `exec <command>` under sh; a second exec fails.
assert !(pkgs.lib.hasPrefix "exec " command);
assert contains "${pkgs.systemd}/bin/systemd-cat";
assert contains "--identifier=stilra-greeter";
assert enabled.services.displayManager.defaultSession == "stilra";
assert builtins.elem "stilra" enabled.services.displayManager.sessionData.sessionNames;
assert contains "${packages.compositor}/bin/stilra-wm";
assert contains "--greeter";
assert contains "${packages.greeter}/bin/stilra-greeter";
assert contains "STILRA_GREETER_USERS=alice bob";
# Names reach the greeter through a whitespace-separated environment variable.
assert !(evaluates { services.stilra.greeter.users = [ "alice bob" ]; });
assert evaluates { services.stilra.greeter.users = [ "a.b-c_1" ]; };
assert !(evaluates { services.stilra.greeter.users = [ "a;b" ]; });
assert !(evaluates { services.stilra.greeter.users = [ "" ]; });
assert contains "XDG_STATE_HOME=/var/lib/stilra-greeter";
assert contains "XDG_CACHE_HOME=/var/lib/stilra-greeter/cache";
# Passwords are typed on the system's layout.
assert contains "XKB_DEFAULT_LAYOUT=us(dvorak),dk";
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
