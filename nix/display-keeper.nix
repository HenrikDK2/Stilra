{ config, lib, stilraPackages, ... }:
let
  greeter = config.services.stilra.greeter;
  cfg = greeter.displayKeeper;
  name = "stilra-display-keeper";
in {
  options.services.stilra.greeter.displayKeeper = {
    enable = lib.mkEnableOption "the render-node bridge between the Stilra greeter and desktop";
    renderNode = lib.mkOption {
      type = lib.types.enum (builtins.genList (n: "/dev/dri/renderD${toString (128 + n)}") 64);
      default = "/dev/dri/renderD128";
      description = "The single render node the keeper may open on the display GPU.";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [{
      assertion = greeter.enable && config.programs.stilra.enable
        && config.services.greetd.settings.terminal.vt == 1;
      message = "The Stilra display keeper requires the Stilra greeter on tty1 and desktop.";
    }];

    users.users.${name} = lib.mkIf greeter.enable {
      isSystemUser = true;
      group = "greeter";
    };
    systemd.services.${name} = lib.mkIf greeter.enable {
      description = "Stilra display handoff keeper";
      wantedBy = [ "greetd.service" ];
      before = [ "greetd.service" ];
      serviceConfig = {
        Type = "exec";
        ExecStart = "${stilraPackages.compositor}/bin/wm --display-keeper";
        Restart = "on-failure";
        RestartSec = 2;
        User = name;
        Group = "greeter";
        SupplementaryGroups = [ "render" ];
        RuntimeDirectory = name;
        RuntimeDirectoryMode = "0755";
        UMask = "0027";
        DevicePolicy = "closed";
        DeviceAllow = [ "${cfg.renderNode} r" ];
        CapabilityBoundingSet = "";
        NoNewPrivileges = true;
        RestrictAddressFamilies = [ "AF_UNIX" ];
        ProtectSystem = "strict";
        ProtectHome = true;
        PrivateTmp = true;
        ProtectKernelTunables = true;
        ProtectKernelModules = true;
        ProtectKernelLogs = true;
        ProtectControlGroups = true;
        RestrictNamespaces = true;
        RestrictRealtime = true;
        RestrictSUIDSGID = true;
        LockPersonality = true;
      };
    };
  };
}
