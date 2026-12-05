{ config, lib, pkgs, stilraPackages, ... }:
let
  cfg = config.programs.stilra;
in {
  imports = [ ./options.nix ];

  options.programs.stilra.installDefaults = lib.mkEnableOption "system-wide Stilra configuration defaults";

  config = lib.mkIf cfg.enable {
    environment.systemPackages = [ stilraPackages.compositor ]
      ++ lib.mapAttrsToList (name: _: stilraPackages.${name})
        (lib.filterAttrs (name: enabled: enabled && name != "portal") cfg.components);
    services.displayManager.sessionPackages = [ stilraPackages.compositor ];
    xdg.portal = lib.mkIf cfg.components.portal {
      enable = true;
      extraPortals = [ stilraPackages.portal ];
      configPackages = [ stilraPackages.portal ];
    };
    environment.sessionVariables.STILRA_DEFAULT_CONFIG = lib.mkIf cfg.installDefaults "/etc/stilra/config";
    environment.etc."stilra/config" = lib.mkIf cfg.installDefaults {
      source = import ./validated-config.nix {
        inherit pkgs;
        inherit (cfg) settings extraConfig;
        wm = stilraPackages.compositor;
      };
    };
  };
}
