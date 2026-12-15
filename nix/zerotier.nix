{ config, lib, pkgs, ... }:
let
  cfg = config.programs.stilra;
  zt = config.services.zerotierone;
  cli = "${zt.package}/bin/zerotier-cli";
in {
  imports = [ ./zerotier-members.nix ];
  options.programs.stilra.zerotierStatusGroup = lib.mkOption {
    type = lib.types.nullOr lib.types.str;
    default = "wheel";
    description = "Group allowed to read ZeroTier panel status. Set to null to disable the status socket.";
  };

  options.programs.stilra.zerotierMetrics = lib.mkOption {
    type = lib.types.bool;
    default = true;
    description = ''
      Turn on ZeroTier's metrics file (`enableMetrics` in local.conf). The panel reads path
      and latency counters from the world-readable `metrics.prom`, which ZeroTier 1.16.1 and
      later no longer write by default. Setting any `services.zerotierone.localConf` makes
      NixOS manage `local.conf` and back up a hand-written one to `local.conf.bak`.
    '';
  };

  config = lib.mkIf (cfg.enable && cfg.components.panel && zt.enable) {
    services.zerotierone.localConf = lib.mkIf cfg.zerotierMetrics { settings.enableMetrics = lib.mkDefault true; };
    environment.systemPackages = [ pkgs.iproute2 ];
    systemd.sockets.stilra-zerotier = lib.mkIf (cfg.zerotierStatusGroup != null) {
      wantedBy = [ "sockets.target" ];
      socketConfig = {
        ListenStream = "/run/stilra-zerotier.sock";
        Accept = true;
        SocketMode = "0660";
        SocketGroup = cfg.zerotierStatusGroup;
        MaxConnections = 4;
        RemoveOnStop = true;
      };
    };

    # Never read from the client. Only the distribution CLI accesses service credentials.
    systemd.services."stilra-zerotier@" = lib.mkIf (cfg.zerotierStatusGroup != null) {
      serviceConfig = {
        StandardInput = "null";
        StandardOutput = "socket";
        StandardError = "null";
        RuntimeMaxSec = 5;
        TimeoutStopSec = 1;
        MemoryMax = "64M";
        NoNewPrivileges = true;
        CapabilityBoundingSet = "";
        ProtectSystem = "strict";
        ProtectHome = true;
        PrivateTmp = true;
        PrivateDevices = true;
        RestrictAddressFamilies = [ "AF_INET" "AF_INET6" "AF_UNIX" ];
        IPAddressDeny = "any";
        IPAddressAllow = "localhost";
      };
      script = ''
        set -euo pipefail
        {
          ${cli} -j info && ${cli} -j listnetworks
        } | ${pkgs.jq}/bin/jq -ces '
          select(length == 2 and (.[1] | type == "array")) |
          {info: (.[0] | {address, online}),
           networks: (.[1] | map({nwid: (.nwid // .id), name, status, assignedAddresses, portDeviceName}))}
        '
      '';
    };
  };
}
