{ config, lib, pkgs, stilraPackages, ... }:
let
  cfg = config.programs.stilra;
in {
  imports = [ ./options.nix ];
  config = lib.mkIf cfg.enable {
    home.sessionVariables = {
      XCURSOR_THEME = lib.mkDefault cfg.cursor.theme;
      XCURSOR_SIZE = lib.mkDefault (toString cfg.cursor.size);
    };
    home.packages = [ stilraPackages.compositor ]
      ++ lib.mapAttrsToList (name: _: stilraPackages.${name})
        (lib.filterAttrs (_: enabled: enabled) cfg.components);
    xdg.configFile."stilra/config".source = import ./validated-config.nix {
      inherit pkgs;
      inherit (cfg) settings extraConfig;
      wm = stilraPackages.compositor;
    };
  };
}
