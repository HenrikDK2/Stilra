{ config, lib, pkgs, stilraPackages, ... }:
let
  cfg = config.programs.stilra;
  greeter = config.services.stilra.greeter;
  greeterKeyring = cfg.enable && cfg.components.polkit && config.services.gnome.gnome-keyring.enable;
in {
  imports = [ ./options.nix ];

  options.programs.stilra.installDefaults = lib.mkEnableOption "system-wide Stilra configuration defaults";

  options.services.stilra.greeter = {
    enable = lib.mkEnableOption "the Stilra graphical login screen through greetd";
    users = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [];
      description = "Accounts offered by the greeter. An empty list selects local accounts within the login UID range.";
    };
  };

  config = lib.mkMerge [ (lib.mkIf cfg.enable {
    environment.systemPackages = [ stilraPackages.compositor stilraPackages.stilra-profile ]
      ++ lib.mapAttrsToList (name: _: stilraPackages.${name})
        (lib.filterAttrs (name: enabled: enabled && name != "portal") cfg.components);
    fonts.packages = [ pkgs.inter ];
    # The compositor reads the monitor's brightness (DDC/CI VCP 0x10, read-only) from the
    # I2C adapter of each display connector. uaccess hands exactly those nodes to the
    # logged-in seat user, as ddcutil's rule does, but not the SMBus/sensor adapters.
    boot.kernelModules = [ "i2c-dev" ];
    services.udev.extraRules = ''
      SUBSYSTEM=="i2c-dev", ATTR{name}=="AMDGPU*|AUX *|DPDDC*|*DDC*|i915 gmbus*|NVIDIA i2c adapter*|nvkm-*|mgag200*|ast_*|Radeon*|radeon*|card*|DP-*|HDMI-*|eDP-*", TAG+="uaccess"
    '';
    security.pam.services.stilra-lock = lib.mkIf cfg.components.lock {};
    services.displayManager.sessionPackages = [ stilraPackages.compositor ];
    systemd.packages = [ stilraPackages.compositor ];
    xdg.portal = lib.mkIf (cfg.components.portal || cfg.components.files) {
      enable = true;
      extraPortals = lib.optional cfg.components.portal stilraPackages.portal
        ++ lib.optional cfg.components.files stilraPackages.files;
      configPackages = lib.optional cfg.components.portal stilraPackages.portal;
      config.wm = lib.mkIf (!cfg.components.portal) {
        default = [ "kde" "gtk" ];
        "org.freedesktop.impl.portal.FileChooser" = [ "files" "kde" "gtk" ];
      };
    };
    environment.sessionVariables.STILRA_DEFAULT_CONFIG = lib.mkIf cfg.installDefaults "/etc/stilra/config";
    environment.sessionVariables.STILRA_SEEK = lib.mkIf (!cfg.components.stilra-seek) "off";
    environment.sessionVariables.XKB_DEFAULT_LAYOUT = lib.mkDefault config.services.xserver.xkb.layout;
    environment.sessionVariables.XCURSOR_THEME = lib.mkDefault cfg.cursor.theme;
    environment.sessionVariables.XCURSOR_SIZE = lib.mkDefault (toString cfg.cursor.size);
    environment.etc."stilra/config" = lib.mkIf cfg.installDefaults {
      source = import ./validated-config.nix {
        inherit pkgs;
        inherit (cfg) settings extraConfig;
        wm = stilraPackages.compositor;
      };
    };
  }) (lib.mkIf greeter.enable {
    programs.stilra.enable = lib.mkDefault true;
    services.displayManager.defaultSession = lib.mkDefault "stilra";
    services.greetd.enable = true;
    services.greetd.settings.general.source_profile = lib.mkDefault true;
    # greetd uses the login PAM stack, which GNOME Keyring configures.
    services.gnome.gnome-keyring.enable = lib.mkIf (cfg.enable && cfg.components.polkit) (lib.mkDefault true);
    # The systemd user-bus bridge also opens login sessions. Prevent it from
    # starting a keyring daemon without a password before the greeter login.
    security.pam.services.login.rules = lib.mkIf greeterKeyring {
      auth.gnome_keyring.settings.only_if = lib.mkDefault "greetd";
      session.gnome_keyring.settings.only_if = lib.mkDefault "greetd";
    };
    systemd.tmpfiles.rules = [
      "d /var/lib/stilra-greeter 0700 greeter greeter -"
      "d /var/lib/stilra-greeter/cache 0700 greeter greeter -"
      "d /var/lib/stilra-greeter/logs 0700 greeter greeter -"
    ];
    services.greetd.settings.default_session = {
      user = "greeter";
      command = lib.escapeShellArgs ([
        "${pkgs.systemd}/bin/systemd-cat" "--identifier=stilra-greeter"
        "${pkgs.coreutils}/bin/env"
        "XDG_STATE_HOME=/var/lib/stilra-greeter"
        "XDG_CACHE_HOME=/var/lib/stilra-greeter/cache"
        "STILRA_LOG_DIR=/var/lib/stilra-greeter/logs"
        "XDG_DATA_DIRS=${config.services.displayManager.sessionData.desktops}/share:/run/current-system/sw/share:/usr/share"
      ] ++ lib.optional (greeter.users != []) "STILRA_GREETER_USERS=${lib.concatStringsSep " " greeter.users}" ++ [
        "${stilraPackages.compositor}/bin/wm"
        "--backend" "kms"
        "--greeter" "${stilraPackages.greeter}/bin/stilra-greeter"
      ]);
    };
  }) ];
}
