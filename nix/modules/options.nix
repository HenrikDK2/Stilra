{ config, lib, ... }:
let
  inherit (lib) mkEnableOption mkOption types;
  optional = type: description: mkOption {
    type = types.nullOr type;
    default = null;
    description = description + " If unset, Stilra supplies its own default.";
  };
  block = options: types.submodule {
    freeformType = types.attrsOf types.anything;
    inherit options;
  };
  optionalBlock = options: description: optional (block options) description;
  enum = types.enum;
  text = optional types.str;
  color = types.strMatching "#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?";
  wallpaper = {
    color = optional (types.strMatching "#[0-9a-fA-F]{6}") "Wallpaper background color.";
    path = optional (types.either types.path types.str) "Wallpaper image or directory.";
    mode = optional (enum [ "fill" "fit" "stretch" "center" "tile" "solid" ]) "Wallpaper placement.";
    interval = text "Slideshow interval with a time unit.";
    order = optional (enum [ "random" "sorted" ]) "Slideshow order.";
    transition = optional (enum [ "none" "fade" "slide" "wipe" ]) "Slideshow transition.";
    duration = text "Transition duration with a time unit.";
  };
in {
  options.programs.stilra = {
    enable = mkEnableOption "Stilra";
    cursor = {
      theme = mkOption {
        type = types.str;
        default = "Sunity-cursors";
        description = "Xcursor theme name for the Stilra session.";
      };
      size = mkOption {
        type = types.ints.between 1 4294967295;
        default = 24;
        description = "Nominal cursor size in pixels before output scaling.";
      };
    };
    components = lib.genAttrs [ "panel" "notifications" "files" "wallpaper" "osd" "polkit" "lock" "portal" "screenshot" "image-viewer" "stilra-task-manager" "stilra-seek" ]
      (name: mkOption {
        type = types.bool;
        default = true;
        description = "Install the Stilra ${name} component.";
      });

    keyboardOnlyRecorders = mkOption {
      default = [];
      type = types.listOf (types.strMatching "[a-zA-Z0-9._-]+");
      example = [ "discord" ];
      description = ''
        Wayland app IDs whose shortcut recorders only accept keyboard input.
        While focused under the pointer these apps receive Mouse 4/5 as F13/F14.
        Matching global shortcut grants still use the physical mouse buttons.
      '';
    };

    globalShortcuts = mkOption {
      default = {};
      description = "Preapprove matching app IDs, shortcut IDs, keys and required modifiers without redirecting different shortcuts.";
      type = types.attrsOf (types.attrsOf (types.submodule {
        options = let
          modifiers = description: mkOption {
            type = types.listOf (enum [ "Ctrl" "Alt" "Shift" "Super" ]);
            default = [];
            inherit description;
          };
        in {
          key = mkOption {
            type = types.strMatching "[a-zA-Z0-9_-]+";
            description = "Mouse4, Mouse5, a BTN_* button or an XKB key name.";
          };
          requiredModifiers = modifiers "Modifiers that must be down at press time.";
          allowedModifiers = modifiers "Additional modifiers that may be down.";
          ignoreAdditionalModifiers = mkEnableOption "all additional modifiers";
        };
      }));
    };

    settings = mkOption {
      apply = settings: lib.recursiveUpdate settings
        (lib.genAttrs (map (id: "app ${id}") config.programs.stilra.keyboardOnlyRecorders)
          (_: { side-button-keys = true; }));
      default = {};
      description = "Declarative Stilra configuration, including freeform settings and blocks.";
      type = block {
        task-manager = optionalBlock {
          initial-view = optional (enum [ "all" "applications" "background" "system" ])
            "Process filter selected when Task Manager opens. Defaults to applications.";
        } "Task Manager settings.";
        output = optionalBlock {
          workspaces = optional (enum [ "free" "numbered" ])
            "free gives every monitor its own current workspace; numbered makes workspace N belong to monitor N.";
          scale = optional (types.either types.number types.str) "Default output scale.";
          vrr = optional (enum [ "off" "on" "auto" ]) "Variable refresh rate policy.";
          reference-white = optional (types.either (types.ints.between 80 1000) (enum [ "auto" "@default" ]))
            "SDR reference white in nits; auto resolves remembered state, the EDID frame average clamped to 200-500 nits, then 200 nits.";
          peak = optional (types.either types.number types.str) "HDR peak luminance in nits; unset uses the EDID, else 1000.";
          min = optional (types.either types.number types.str) "HDR minimum luminance in nits; unset uses the EDID, else 0.005.";
          sdr-gamut = optional (enum [ "native" "srgb" ])
            "Gamut of SDR content on an HDR output: the panel's EDID primaries (native, default) or colorimetric sRGB.";
          hdr = optional (types.either types.bool (enum [ "on" "auto" "off" ]))
            "Default HDR signalling of outputs without their own hdr: on (yes), off (no) or auto (HDR only while a visible surface has HDR content); unset enables HDR when the display reports it.";
          hdr-metadata = optional (enum [ "average" "content" "none" ])
            "HDR InfoFrame: average (default) sends EDID primaries and the EDID frame average as every level, content sends peak and SDR white, none sends 0.";
          vividness = optional (types.either (types.ints.between 0 100) (types.strMatching "[0-9]+%"))
            "Colorimetric sRGB saturation boost as a percentage.";
          icc = optional (types.either types.path types.str) "ICC v2/v4 profile for the output.";
          night-temperature = optional (types.either (types.ints.between 1700 6500) (types.strMatching "[0-9]+[Kk]"))
            "Night light color temperature in kelvin.";
          night-from = text "Night light start: HH:MM, sunrise or sunset.";
          night-to = text "Night light end: HH:MM, sunrise or sunset.";
          night-fade = text "Night light fade duration with a time unit.";
          latitude = optional (types.either types.number types.str) "Latitude in degrees for sunrise and sunset.";
          longitude = optional (types.either types.number types.str) "Longitude in degrees for sunrise and sunset.";
          brightness = optional (types.either (types.ints.between 10 100) (types.strMatching "[0-9]+%"))
            "Default output brightness as a percentage.";
          xwayland-scale = optional (enum [ "native" "upscale" ]) "XWayland scaling policy.";
          xwayland-acceleration = optional (enum [ "auto" "off" ])
            "XWayland GPU acceleration (DRI3): auto uses glamor when a render node exists, off forces software.";
        } "Default output settings. Use attributes named `output NAME` for named outputs.";
        outputs = mkOption {
          default = {};
          description = "Named output blocks, indexed by connector name or by \"MAKE MODEL SERIAL\" as `stilra output` lists it.";
          type = types.attrsOf (block {
            enabled = optional types.bool "Enable this output.";
            primary = optional types.bool "Make this the primary output.";
            workspaces = optional (types.listOf (types.ints.between 1 10)) "Workspaces that always open on this output.";
            scale = optional (types.either types.number types.str) "Output scale.";
            position = optional (types.either types.str (types.listOf types.int)) "Logical X,Y position.";
            mode = text "Mode in WxH[@Hz] format.";
            hdr = optional (types.either types.bool (enum [ "on" "auto" "off" ]))
              "HDR signalling of this output: on (yes), off (no) or auto (HDR only while a visible surface has HDR content); unset takes the output block's hdr, else enables HDR when the display reports it.";
            vrr = optional (enum [ "off" "on" "auto" ]) "Variable refresh rate policy.";
            transform = optional (enum [
              "normal" "90" "180" "270" "flipped" "flipped-90" "flipped-180" "flipped-270"
            ]) "Output orientation.";
          });
        };
        keybinds = optional (types.attrsOf (types.nullOr types.str))
          "Map key combinations to actions. A null action removes the binding.";
        panel = optional (types.either (types.either types.bool (enum [ "on" "off" "@default" ])) (block {
          enabled = optional types.bool "Start the panel with the compositor.";
          outputs = optional (types.either types.str (types.listOf types.str))
            "Outputs with a panel: all, primary, or a list of names as in outputs.";
          font = text "Panel proportional font family or path.";
          mono = text "Panel monospace font family or path.";
          clock = optional (enum [ "12h" "24h" ]) "Clock format.";
          week = optional (enum [ "iso" "none" ]) "Calendar week numbering.";
          dock = optional (types.either types.str (types.listOf types.str)) "Ordered dock desktop file IDs.";
          icon-theme = text "Freedesktop icon theme name.";
        })) "Panel settings or a top-level panel switch.";
        notifications = optional (types.either (types.either types.bool (enum [ "on" "off" "@default" ])) (block {
          do-not-disturb = optional types.bool "Silence notifications and retain missed entries.";
          sound = optional types.bool "Play eligible notification sounds.";
          position = optional (enum [ "top-left" "top-center" "top-right" "bottom-left" "bottom-center" "bottom-right" ]) "Native toast anchor.";
          width = optional (types.ints.between 160 640) "Native toast width in logical pixels.";
          margin = optional (types.ints.between 0 96) "Native toast margin in logical pixels.";
          visible-count = optional (types.ints.between 1 6) "Maximum native toast cards.";
          timeout-ms = optional (types.ints.between 0 3600000) "Default notification lifetime in milliseconds.";
          exclude = text "Comma-separated desktop entries to suppress completely.";
          mute = text "Comma-separated desktop entries to display silently.";
        })) "Notification settings or a top-level daemon switch.";
        wallpaper = optional (types.either (types.either types.bool (enum [ "on" "off" ])) (block wallpaper))
          "Wallpaper settings or a top-level wallpaper switch.";
        wallpapers = mkOption {
          default = {};
          description = "Wallpaper settings of single monitors, named as in outputs; the rest comes from wallpaper.";
          type = types.attrsOf (block wallpaper);
        };
        image-viewer = optionalBlock {
          transition = optional (enum [ "none" "fade" "slide" ]) "Image change animation, shared by the standalone and Files viewers.";
        } "Image Viewer settings.";
        theme = optional (types.attrsOf color) "Shared color token overrides.";
      };
    };

    extraConfig = mkOption {
      type = types.lines;
      default = "";
      description = "Literal Stilra configuration appended after the generated settings.";
    };
  };
}
