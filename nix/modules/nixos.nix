{ config, lib, pkgs, stilraPackages, ... }:
let
  cfg = config.programs.stilra;
  greeter = config.services.stilra.greeter;
  greeterKeyring = cfg.enable && cfg.components.polkit && config.services.gnome.gnome-keyring.enable;
  # The greeter's compositor: the store binary, never the CAP_SYS_NICE wrapper.
  greeterCompositor = "${stilraPackages.compositor}/bin/stilra-wm";
  # `layout` and `variant` lists as the layout names Stilra reads: `us(dvorak),dk`.
  keyboardLayouts = let
    inherit (config.services.xserver) xkb;
    variants = lib.splitString "," xkb.variant;
    named = index: layout: let
      variant = if index < lib.length variants then lib.elemAt variants index else "";
    in if variant == "" then layout else "${layout}(${variant})";
  in lib.concatStringsSep "," (lib.imap0 named (lib.splitString "," xkb.layout));
  # The portal speaks PipeWire's private shared-memory ABI by hand (nix/upstream-pins.toml).
  pipewirePin = lib.findFirst (pin: pin.nixpkgs == "pipewire") null
    (builtins.fromTOML (builtins.readFile ../upstream-pins.toml)).pin;
  pipewireVersion = config.services.pipewire.package.version;
  pipewireVerified = !(lib.versionOlder pipewireVersion pipewirePin.min)
    && !(lib.versionOlder pipewirePin.verified pipewireVersion);
in {
  imports = [ ./options.nix ./zerotier.nix ./samba.nix ./display-keeper.nix ./greeter-backdrop.nix ];

  options.programs.stilra.installDefaults = lib.mkEnableOption "system-wide Stilra configuration defaults";

  options.services.stilra.greeter = {
    enable = lib.mkEnableOption "the Stilra graphical login screen through greetd";
    users = lib.mkOption {
      type = lib.types.listOf (lib.types.strMatching "[a-zA-Z0-9_.][a-zA-Z0-9_.-]{0,31}");
      example = [ "alice" ];
      default = [];
      description = "Accounts offered by the greeter. Names use letters, digits, `_`, `.` and `-` (at most 32 characters); the list is passed to the greeter whitespace-separated. An empty list selects local accounts within the login UID range.";
    };
  };

  config = lib.mkMerge [ (lib.mkIf cfg.enable {
    environment.systemPackages = [ stilraPackages.compositor stilraPackages.stilra-profile ]
      ++ lib.mapAttrsToList (name: _: stilraPackages.${name})
        (lib.filterAttrs (name: enabled: enabled && name != "portal") cfg.components)
      # GVfs starts wsdd in discovery-only mode from the session PATH.
      ++ lib.optionals cfg.components.files [ pkgs.libimobiledevice pkgs.wsdd ];
    fonts.packages = [ pkgs.inter pkgs.noto-fonts-color-emoji ];
    # Mesa in /run/opengl-driver carries lavapipe, the renderer without a usable GPU.
    hardware.graphics.enable = lib.mkDefault true;
    warnings = lib.optional (!config.hardware.graphics.enable)
      "programs.stilra: hardware.graphics.enable is off, so the system Mesa (and its lavapipe software renderer, the fallback without a usable GPU) is missing from /run/opengl-driver."
      ++ lib.optional (cfg.components.portal && !pipewireVerified)
      "programs.stilra: PipeWire ${pipewireVersion} is outside the releases Stilra's screen sharing was verified with (${pipewirePin.min} to ${pipewirePin.verified}). The portal still tries it; a changed shared-memory layout fails the share with a desktop notification. Update Stilra, or see docs/development/upstream-pins.md in the Stilra repository.";
    # Foreign GUI binaries can load libEGL.so.1 at runtime through nix-ld.
    programs.nix-ld.libraries = lib.mkIf config.programs.nix-ld.enable [ pkgs.libglvnd ];
    services.udisks2.enable = lib.mkIf cfg.components.files (lib.mkDefault true);
    services.gvfs.enable = lib.mkIf cfg.components.files (lib.mkDefault true);
    services.usbmuxd.enable = lib.mkIf cfg.components.files (lib.mkDefault true);
    security.polkit = lib.mkIf ((cfg.components.stilra-task-manager || cfg.components.files) && cfg.components.polkit) {
      enable = lib.mkDefault true;
      enablePkexecWrapper = lib.mkDefault true;
    };
    # Stilra's agent invokes the distribution PAM helper directly, not its socket unit.
    security.wrappers.polkit-agent-helper-1 = lib.mkIf (cfg.components.polkit && config.security.polkit.enable) {
      source = lib.mkDefault "${lib.getLib config.security.polkit.package}/lib/polkit-1/polkit-agent-helper-1";
      owner = lib.mkDefault "root";
      group = lib.mkDefault "root";
      setuid = lib.mkDefault true;
    };
    # The desktop session's compositor gets CAP_SYS_NICE (and nothing else, so its bounding
    # set stays unchanged) for its HIGH-priority Vulkan queue, and drops it on every thread
    # before any client starts; it never keeps it when loader, driver or layer variables
    # are set. stilra-session execs this constant path; no other binary gets a capability.
    # Only root and the `users` group (every isNormalUser account) may run it: system and
    # service accounts, the greeter's included, cannot. Users outside the group start the
    # store compositor (logged) on the default queue priority.
    security.wrappers.stilra-wm = {
      source = "${stilraPackages.compositor}/bin/.stilra-wm-wrapped";
      capabilities = "cap_sys_nice+p";
      setuid = false;
      owner = "root";
      group = lib.mkDefault "users";
      permissions = "u+rx,g+x";
    };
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
    environment.sessionVariables.XKB_DEFAULT_LAYOUT = lib.mkDefault keyboardLayouts;
    environment.sessionVariables.XCURSOR_THEME = lib.mkDefault cfg.cursor.theme;
    environment.sessionVariables.XCURSOR_SIZE = lib.mkDefault (toString cfg.cursor.size);
    environment.etc."stilra/global-shortcuts" = lib.mkIf (cfg.globalShortcuts != {}) {
      text = import ../lib/shortcut-preferences.nix {
        inherit lib;
        inherit (cfg) keyboardOnlyRecorders;
        shortcuts = cfg.globalShortcuts;
      };
    };
    environment.etc."stilra/config" = lib.mkIf cfg.installDefaults {
      source = import ../lib/validated-config.nix {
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
    # nixpkgs restarts greetd only after a clean exit, and getty@tty1 is disabled, so a crashed
    # greeter would leave the seat without a login screen. Always bring it back, without a start limit.
    systemd.services.greetd.serviceConfig = {
      Restart = lib.mkForce "always";
      RestartSec = lib.mkDefault "2s";
    };
    systemd.services.greetd.unitConfig.StartLimitIntervalSec = lib.mkDefault 0;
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
        "XKB_DEFAULT_LAYOUT=${keyboardLayouts}"
        "XDG_DATA_DIRS=${config.services.displayManager.sessionData.desktops}/share:/run/current-system/sw/share:/usr/share"
      ] ++ lib.optional greeter.displayKeeper.enable "STILRA_GREETER_HANDOFF=1"
        ++ lib.optional (greeter.users != []) "STILRA_GREETER_USERS=${lib.concatStringsSep " " greeter.users}" ++ [
        greeterCompositor
        "--backend" "kms"
        "--greeter" "${stilraPackages.greeter}/bin/stilra-greeter"
      ]);
    };
  }) ];
}
