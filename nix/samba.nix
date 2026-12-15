{ config, lib, stilraPackages, ... }:
let
  cfg = config.programs.stilra;
  samba = config.services.samba;
  helper = stilraPackages.stilra-samba-admin.override { samba = samba.package; };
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
in {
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
        assertion = samba.enable && samba.smbd.enable;
        message = "Enable services.samba and smbd before using Stilra Samba administration.";
      }
      {
        assertion = settings.${marker} == section
          && lib.all (name: supported name && direct others.${name}) (builtins.attrNames others);
        message = "Stilra requires direct Samba settings and reserves [${marker}]. Remove additional includes, registry settings or conflicting sections.";
      }
    ];
    services.samba.settings.${marker} = section;
    security.polkit = {
      enable = lib.mkDefault true;
      enablePkexecWrapper = lib.mkDefault true;
    };
    environment.systemPackages = [ helper ];
    environment.etc."stilra/samba-admin".source = "${helper}/libexec/stilra-samba-admin";
    environment.etc."stilra/samba-static.json".text = builtins.toJSON declarations;
    environment.etc."stilra/samba-users.json".text =
      builtins.toJSON (lib.mapAttrsToList (_: user: user.name) users);
    # Create once. Rebuilds must never overwrite administrator-approved shares.
    systemd.tmpfiles.settings."50-stilra-samba" = {
      "${directory}".d = { user = "root"; group = "root"; mode = "0755"; };
      "${directory}/shares.conf".f = { user = "root"; group = "root"; mode = "0644"; };
    };
  };
}
