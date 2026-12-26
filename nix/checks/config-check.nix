{ pkgs, wm }:
let
  inherit (pkgs) lib;
  settings = import ./config-example.nix;
  serialize = import ../lib/serialize.nix { inherit lib; };
  evaluated = lib.evalModules {
    modules = [
      ../modules/options.nix
      { programs.stilra = { inherit settings; extraConfig = "bell-flash = off\n"; }; }
    ];
  };
  taskView = view: (lib.evalModules {
    modules = [ ../modules/options.nix { programs.stilra.settings.task-manager.initial-view = view; } ];
  }).config.programs.stilra.settings;
  preferences = rules: import ../lib/shortcut-preferences.nix {
    inherit lib;
    shortcuts = (lib.evalModules {
      modules = [ ../modules/options.nix { programs.stilra.globalShortcuts.app = rules; } ];
    }).config.programs.stilra.globalShortcuts;
  };
  recorder = (lib.evalModules {
    modules = [ ../modules/options.nix { programs.stilra = {
      keyboardOnlyRecorders = [ "app" ];
      settings."app app".workspace = 2;
      globalShortcuts.app.mute = { key = "Mouse5"; ignoreAdditionalModifiers = true; };
      globalShortcuts.app.key.key = "F14";
      globalShortcuts.other.talk.key = "Mouse4";
    }; } ];
  }).config.programs.stilra;
  cfg = evaluated.config.programs.stilra;
  golden = builtins.readFile ./config-example.conf;
in
assert recorder.settings."app app" == { workspace = 2; side-button-keys = true; };
assert (import ../lib/shortcut-preferences.nix {
  inherit lib; inherit (recorder) keyboardOnlyRecorders; shortcuts = recorder.globalShortcuts;
}) == "app\tkey\tF14\napp\tmute\tANY+BTN_EXTRA\tkeyboard-recorder\nother\ttalk\tBTN_SIDE\n";
assert preferences {
  talk = { key = "Mouse4"; ignoreAdditionalModifiers = true; };
  mute = { key = "Mouse5"; requiredModifiers = [ "Super" ]; allowedModifiers = [ "Alt" "Ctrl" ]; };
  exact.key = "F14";
} == "app\texact\tF14\napp\tmute\tLOGO+?ALT+?CTRL+BTN_EXTRA\napp\ttalk\tANY+BTN_SIDE\n";
assert !(builtins.tryEval (preferences {
  invalid = { key = "Mouse4"; requiredModifiers = [ "Ctrl" ]; allowedModifiers = [ "Ctrl" ]; };
})).success;
assert serialize settings == golden;
assert serialize cfg.settings == golden;
assert serialize { panel.dock = []; } == "panel {\n    dock = \"\"\n}\n";
assert serialize { panel = { tray-hidden = []; tray-order = []; }; }
  == "panel {\n    tray-hidden = \"\"\n    tray-order = \"\"\n}\n";
assert serialize { image-viewer.transition = "fade"; } == "image-viewer {\n    transition = fade\n}\n";
assert lib.all (view: serialize (taskView view) == "task-manager {\n    initial-view = ${view}\n}\n")
  [ "all" "applications" "background" "system" ];
assert !(builtins.tryEval (serialize (taskView "unknown"))).success;
assert serialize { menu.actions = [ "a" "b" ]; } == "menu {\n    actions = a b\n}\n";
assert lib.all (item: !(builtins.tryEval (serialize { menu.actions = [ "a" item ]; })).success)
  [ "b\nc" "b\rc" ];
assert serialize {} == "";
import ../lib/validated-config.nix {
  inherit pkgs wm;
  inherit (cfg) settings extraConfig;
}
