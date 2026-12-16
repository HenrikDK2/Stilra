{ config, lib, stilraPackages, ... }:
let
  greeter = config.services.stilra.greeter;
  name = "stilra-greeter-backdrop";
in {
  # Sessions publish the wallpaper frame they show; the login screen shows it next time.
  # The service runs as the greeter, names each account by its peer credentials and
  # stores raw frames only the greeter can read.
  config = lib.mkIf greeter.enable {
    systemd.tmpfiles.rules = [ "d /var/lib/stilra-greeter/backdrops 0700 greeter greeter -" ];
    systemd.services.${name} = {
      description = "Stilra login screen wallpaper";
      wantedBy = [ "greetd.service" ];
      before = [ "greetd.service" ];
      environment.XDG_STATE_HOME = "/var/lib/stilra-greeter";
      serviceConfig = {
        Type = "exec";
        ExecStart = "${stilraPackages.greeter}/bin/stilra-greeter --backdrop-service";
        Restart = "on-failure";
        RestartSec = 2;
        User = "greeter";
        Group = "greeter";
        RuntimeDirectory = name;
        RuntimeDirectoryMode = "0755";
        UMask = "0077";
        ReadWritePaths = [ "/var/lib/stilra-greeter/backdrops" ];
        CapabilityBoundingSet = "";
        NoNewPrivileges = true;
        RestrictAddressFamilies = [ "AF_UNIX" ];
        PrivateNetwork = true;
        PrivateDevices = true;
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
        MemoryDenyWriteExecute = true;
        SystemCallArchitectures = "native";
      };
    };
  };
}
