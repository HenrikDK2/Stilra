{ pkgs, wm }:
let
  inherit (pkgs) lib;
  settings = import ./config-example.nix;
  serialize = import ./serialize.nix { inherit lib; };
  evaluated = lib.evalModules {
    modules = [
      ./options.nix
      { programs.stilra = { inherit settings; extraConfig = "bell-flash = off\n"; }; }
    ];
  };
  taskView = view: (lib.evalModules {
    modules = [ ./options.nix { programs.stilra.settings.task-manager.initial-view = view; } ];
  }).config.programs.stilra.settings;
  cfg = evaluated.config.programs.stilra;
  golden = builtins.readFile ./config-example.conf;
in
assert serialize settings == golden;
assert serialize cfg.settings == golden;
assert serialize { panel.dock = []; } == "panel {\n    dock = \"\"\n}\n";
assert serialize { panel = { tray-hidden = []; tray-order = []; }; }
  == "panel {\n    tray-hidden = \"\"\n    tray-order = \"\"\n}\n";
assert serialize { image-viewer.transition = "fade"; } == "image-viewer {\n    transition = fade\n}\n";
assert lib.all (view: serialize (taskView view) == "task-manager {\n    initial-view = ${view}\n}\n")
  [ "all" "applications" "background" "system" ];
assert !(builtins.tryEval (serialize (taskView "unknown"))).success;
assert serialize {} == "";
import ./validated-config.nix {
  inherit pkgs wm;
  inherit (cfg) settings extraConfig;
}
