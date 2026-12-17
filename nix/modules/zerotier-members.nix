{ config, lib, pkgs, stilraPackages, ... }:
let
  cfg = config.programs.stilra;
  directory = cfg.zerotierDirectory;
  owner = "stilra-zerotier-directory.service";
  source = "/var/lib/stilra-zerotier";
  output = "/run/stilra-zerotier/members";
  networks = pkgs.writeText "stilra-directory-formats.json" (builtins.toJSON directory.networks);
in {
  options.programs.stilra.zerotierDirectory = lib.mkOption {
    default = null;
    description = "Private offline ZeroTier member directory for the panel.";
    type = lib.types.nullOr (lib.types.submodule {
      options = {
        group = lib.mkOption {
          type = lib.types.strMatching "[a-zA-Z_][a-zA-Z0-9_-]*";
          description = "Existing group permitted to read all configured member snapshots.";
        };
        networks = lib.mkOption {
          type = lib.types.attrsOf (lib.types.enum [ "central" "legacy" "controller" "manual" ]);
          description = "Map of lowercase network IDs to administrator export formats.";
        };
      };
    });
  };

  config = lib.mkIf (cfg.enable && cfg.components.panel && config.services.zerotierone.enable
    && directory != null) {
    assertions = [{
      assertion = directory.networks != {} && lib.all
        (id: builtins.match "[0-9a-f]{16}" id != null) (builtins.attrNames directory.networks);
      message = "zerotierDirectory.networks needs at least one 16-digit lowercase hex network ID.";
    }];

    # The long-lived unit owns both directories. Stopping it removes the published files.
    systemd.services.stilra-zerotier-directory = {
      wantedBy = [ "multi-user.target" ];
      restartTriggers = [ networks ];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
        ExecStart = "${pkgs.coreutils}/bin/true";
        Group = directory.group;
        StateDirectory = "stilra-zerotier";
        StateDirectoryMode = "0700";
        RuntimeDirectory = "stilra-zerotier/members";
        RuntimeDirectoryMode = "0750";
      };
    };

    systemd.paths.stilra-zerotier-import = {
      wantedBy = [ owner ];
      partOf = [ owner ];
      pathConfig.PathChanged = source;
    };

    systemd.services.stilra-zerotier-import = {
      wantedBy = [ owner ];
      after = [ owner ];
      partOf = [ owner ];
      serviceConfig = {
        Type = "oneshot";
        Group = directory.group;
        ExecStart = "${stilraPackages.stilra-zerotier-import}/bin/stilra-zerotier-import ${networks} ${source} ${output}";
        UMask = "0027";
        PrivateNetwork = true;
        PrivateDevices = true;
        ProtectHome = true;
        ProtectSystem = "strict";
        ReadWritePaths = [ output ];
        NoNewPrivileges = true;
        CapabilityBoundingSet = "";
        MemoryMax = "256M";
      };
    };
  };
}
