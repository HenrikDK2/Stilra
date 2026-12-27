{ config, lib, stilraPackages, ... }:
let
  cfg = config.programs.stilra;
  samba = config.services.samba;
  helper = stilraPackages.stilra-samba-admin.override { samba = samba.package; };
  guard = stilraPackages.stilra-share-guard.override { samba = samba.package; };
  directory = "/var/lib/stilra-samba";
  marker = "stilra-managed-exports";
  # Samba continues parsing in the last included section. Keep the include
  # after all globals and last in a disabled section. "directory" aliases path.
  section = {
    "-valid" = false;
    directory = "/var/empty";
    include = "${directory}/shares.conf";
  };
  settings = samba.settings;
  normalized = name: lib.toLower (lib.trim name);
  others = removeAttrs settings [ marker ];
  static = removeAttrs others [ "global" ];
  declarations = lib.mapAttrsToList (name: options: {
    inherit name;
    path = options.path or (options.directory or "");
  }) static;
  users = lib.filterAttrs (_: user: user.isNormalUser) config.users.users;
  supported = name:
    !builtins.elem (normalized name) [ marker "global" ] || name == "global";
  direct = options: !lib.any (key:
    builtins.elem (lib.replaceStrings [ " " "\t" ] [ "" "" ] (normalized key))
      [ "include" "configfile" "configbackend" "registryshares" ]
  ) (builtins.attrNames options);
  # Real logins never sign in over SMB; share-only accounts do.
  logins = [ "root" ] ++ lib.mapAttrsToList (_: user: user.name) users;
in {
  imports = [ ./share-guard.nix ];

  options.programs.stilra.sambaAdmin.enable =
    lib.mkEnableOption "administrator-authorized Samba sharing in Files";

  config = lib.mkIf cfg.sambaAdmin.enable {
    assertions = [
      {
        assertion = cfg.enable && cfg.components.files && cfg.components.polkit
          && config.security.polkit.enable && config.security.polkit.enablePkexecWrapper;
        message = "Stilra Samba administration requires Files, Polkit and pkexec.";
      }
      {
        assertion = samba.enable && samba.smbd.enable && !samba.openFirewall
          && !samba.nmbd.enable && !samba.winbindd.enable && !samba.usershares.enable;
        message = "Stilra Samba administration needs smbd only: disable nmbd, winbindd, usershares and services.samba.openFirewall.";
      }
      {
        assertion = !(config.system.etc.overlay.enable or false) || config.system.etc.overlay.mutable;
        message = "Stilra share accounts are userdb records in /etc/userdb and need a mutable /etc.";
      }
      {
        assertion = settings.${marker} == section
          && lib.all (name: supported name && direct others.${name}) (builtins.attrNames others);
        message = "Stilra requires direct Samba settings and reserves [${marker}]. Remove additional includes, registry settings or conflicting sections.";
      }
    ];
    services.samba.smbd.extraArgs = lib.mkAfter [ "--debug-stdout" ];
    services.samba.settings.${marker} = section;
    # Checked again by the helper through testparm before every change.
    services.samba.settings.global = {
      "server role" = "standalone server";
      "passdb backend" = "tdbsam";
      "server min protocol" = "SMB3";
      "server smb encrypt" = "required";
      "server signing" = "mandatory";
      "ntlm auth" = "ntlmv2-only";
      "lanman auth" = false;
      "restrict anonymous" = 2;
      "map to guest" = "Never";
      "disable netbios" = true;
      "smb ports" = "445";
      "load printers" = false;
      "printcap name" = "/dev/null";
      "disable spoolss" = true;
      "server multi channel support" = false;
      "unix extensions" = false;
      "smb3 unix extensions" = false;
      "invalid users" = logins;
      "usershare max shares" = 0;
      "debug syslog format" = "no";
      # Failed sign-ins are level 2, successful ones 3.
      # Negotiate, session setup and tree connect rejections (smb2, auth)
      # name the remote host in the journal; passwords are never logged.
      "log level" = "1 auth_json_audit:3 auth:3 smb2:3";
    };
    services.userdbd.enable = true;
    users.groups.stilra-share = { };
    services.openssh.settings.DenyGroups = lib.mkIf config.services.openssh.enable [ "stilra-share" ];
    security.polkit = {
      enable = lib.mkDefault true;
      enablePkexecWrapper = lib.mkDefault true;
    };
    environment.systemPackages = [ helper ];
    environment.etc."stilra/samba-admin".source = "${helper}/libexec/stilra-samba-admin";
    environment.etc."stilra/samba-static.json".text = builtins.toJSON declarations;
    environment.etc."stilra/share-guard".source = "${guard}/bin/stilra-share-guard";
    environment.etc."stilra/samba-users.json".text =
      builtins.toJSON (lib.mapAttrsToList (_: user: user.name) users);
    # Create once. Rebuilds must never overwrite administrator-approved shares.
    systemd.tmpfiles.settings."50-stilra-samba" = {
      "${directory}".d = { user = "root"; group = "root"; mode = "0755"; };
      "${directory}/shares.conf".f = { user = "root"; group = "root"; mode = "0644"; };
      # People, devices, bans and networks are root-only. Each owner reads
      # their own part from owners/UID.json, which only they can open.
      "${directory}/networks".d = { user = "root"; group = "root"; mode = "0700"; };
      "${directory}/pins".d = { user = "root"; group = "root"; mode = "0700"; };
      # Readable so owners can watch their own view for changes.
      "${directory}/owners".d = { user = "root"; group = "root"; mode = "0755"; };
      "${directory}/people.json".z = { user = "root"; group = "root"; mode = "0600"; };
      "${directory}/bans.json".z = { user = "root"; group = "root"; mode = "0600"; };
      "/etc/userdb".d = { user = "root"; group = "root"; mode = "0755"; };
    };
  };
}
