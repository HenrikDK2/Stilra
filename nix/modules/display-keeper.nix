{ config, lib, stilraPackages, ... }:
let
  greeter = config.services.stilra.greeter;
  cfg = greeter.displayKeeper;
  name = "stilra-display-keeper";
  zfs = config.boot.zfs;
  # Without fbcon on tty1, console passphrase prompts are invisible.
  bootPrompt = config.boot.initrd.luks.devices != { }
    || zfs.enabled && !builtins.elem zfs.requestEncryptionCredentials [ false [ ] ]
    || config.boot.supportedFilesystems.bcachefs or false
    || config.boot.initrd.supportedFilesystems.bcachefs or false;
in {
  options.services.stilra.greeter.displayKeeper = {
    enable = lib.mkOption {
      type = lib.types.bool;
      default = greeter.enable && !bootPrompt;
      defaultText = lib.literalMD ''
        `true` with the Stilra greeter, unless boot may prompt for a passphrase:
        any `boot.initrd.luks.devices`, ZFS requesting encryption credentials,
        or bcachefs
      '';
      description = ''
        Whether to keep the display link between the Stilra greeter and desktop.
        Also adds the `fbcon=vc:2-63` kernel parameter, which hides boot and
        rescue console messages on tty1.
      '';
    };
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

    # Logind's text-mode restore on tty1 would otherwise let fbcon modeset.
    boot.kernelParams = [ "fbcon=vc:2-63" ];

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
        ExecStart = "${stilraPackages.compositor}/bin/stilra-wm --display-keeper";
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
