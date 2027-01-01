{ config, lib, pkgs, stilraPackages, ... }:
let
  cfg = config.programs.stilra;
  pointerCursor = config.home.pointerCursor or null;
  pointerCursorEnabled = pointerCursor != null && (pointerCursor.enable or true);
in {
  imports = [ ./options.nix ];
  config = lib.mkIf cfg.enable {
    # home.pointerCursor exports the same variables (size as an integer); it owns them when enabled.
    home.sessionVariables = {
      XCURSOR_THEME = lib.mkIf (!pointerCursorEnabled) (lib.mkDefault cfg.cursor.theme);
      XCURSOR_SIZE = lib.mkIf (!pointerCursorEnabled) (lib.mkDefault cfg.cursor.size);
      STILRA_SEEK = lib.mkIf (!cfg.components.stilra-seek) "off";
    };
    home.packages = [ stilraPackages.compositor stilraPackages.stilra-profile pkgs.inter pkgs.noto-fonts-color-emoji ]
      ++ lib.mapAttrsToList (name: _: stilraPackages.${name})
        (lib.filterAttrs (_: enabled: enabled) cfg.components);
    xdg.configFile."xdg-desktop-portal/wm-portals.conf" = lib.mkIf (cfg.components.portal || cfg.components.files) {
      source = if cfg.components.portal then ../../packages/stilra-wm/portal/data/wm-portals.conf
        else pkgs.writeText "wm-portals.conf" ''
          [preferred]
          default=kde;gtk
          org.freedesktop.impl.portal.FileChooser=files;kde;gtk
        '';
    };
    xdg.configFile."stilra/global-shortcuts" = lib.mkIf (cfg.globalShortcuts != {}) {
      text = import ../lib/shortcut-preferences.nix {
        inherit lib;
        inherit (cfg) keyboardOnlyRecorders;
        shortcuts = cfg.globalShortcuts;
      };
    };
    xdg.configFile."stilra/config.managed".source = import ../lib/validated-config.nix {
      inherit pkgs;
      inherit (cfg) settings extraConfig;
      wm = stilraPackages.compositor;
    };
    xdg.configFile."stilra/config.embedded".source = pkgs.runCommand "stilra-embedded-config" {} ''
      ${stilraPackages.compositor}/bin/stilra config default > "$out"
      cat ${../../packages/stilra-panel/session/src/config/default.conf} \
          ${../../libs/services/config/src/default-theme.conf} \
          ${../../packages/stilra-wallpaper/main/src/default.conf} \
          ${../../packages/stilra-wm/portal/src/config/default.conf} >> "$out"
    '';
  };
}
