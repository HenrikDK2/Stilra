{ lib, ... }:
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
in {
  options.programs.stilra = {
    enable = mkEnableOption "Stilra";
    components = lib.genAttrs [ "panel" "files" "wallpaper" "osd" "lock" "portal" ]
      (name: mkOption {
        type = types.bool;
        default = true;
        description = "Install the Stilra ${name} component.";
      });

    settings = mkOption {
      default = {};
      description = "Declarative Stilra configuration, including freeform settings and blocks.";
      type = block {
        output = optionalBlock {
          scale = optional (types.either types.number types.str) "Default output scale.";
          reference-white = optional (types.either (types.ints.between 80 1000) (enum [ "@default" ]))
            "SDR reference white in nits.";
          brightness = optional (types.either (types.ints.between 10 100) (types.strMatching "[0-9]+%"))
            "Default output brightness as a percentage.";
          xwayland-scale = optional (enum [ "native" "upscale" ]) "XWayland scaling policy.";
        } "Default output settings. Use attributes named `output NAME` for named outputs.";
        outputs = mkOption {
          default = {};
          description = "Named output blocks, indexed by connector name.";
          type = types.attrsOf (block {
            enabled = optional types.bool "Enable this output.";
            scale = optional (types.either types.number types.str) "Output scale.";
            position = optional (types.either types.str (types.listOf types.int)) "Logical X,Y position.";
            mode = text "Mode in WxH[@Hz] format.";
            hdr = optional types.bool "Enable HDR on this output.";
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
          theme = optional (enum [ "dark" "light" ]) "Panel base palette.";
          font = text "Panel proportional font family or path.";
          mono = text "Panel monospace font family or path.";
          clock = optional (enum [ "12h" "24h" ]) "Clock format.";
          week = optional (enum [ "iso" "none" ]) "Calendar week numbering.";
          dock = optional (types.either types.str (types.listOf types.str)) "Ordered dock desktop file IDs.";
          icon-theme = text "Freedesktop icon theme name.";
        })) "Panel settings or a top-level panel switch.";
        wallpaper = optional (types.either (types.either types.bool (enum [ "on" "off" ])) (block {
          color = optional (types.strMatching "#[0-9a-fA-F]{6}") "Wallpaper background color.";
          path = optional (types.either types.path types.str) "Wallpaper image or directory.";
          mode = optional (enum [ "fill" "fit" "stretch" "center" "tile" "solid" ]) "Wallpaper placement.";
          interval = text "Slideshow interval with a time unit.";
          order = optional (enum [ "random" "sorted" ]) "Slideshow order.";
          transition = optional (enum [ "none" "fade" "slide" "wipe" ]) "Slideshow transition.";
          duration = text "Transition duration with a time unit.";
        })) "Wallpaper settings or a top-level wallpaper switch.";
        theme = optionalBlock (lib.genAttrs [
          "accent" "accent-ink" "accent-text" "accent-soft" "text-1" "text-2" "text-3"
          "glass" "popover" "card" "hover" "separator" "border" "highlight" "shadow"
          "focus" "ws-empty" "ws-occupied" "ws-active" "toggle-off" "slider-track"
          "badge" "danger" "rec" "on-rec" "success"
        ] (name: optional color "Theme color for ${name}.")) "Shared palette overrides.";
      };
    };

    extraConfig = mkOption {
      type = types.lines;
      default = "";
      description = "Literal Stilra configuration appended after the generated settings.";
    };
  };
}
