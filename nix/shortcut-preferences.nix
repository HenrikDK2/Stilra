# Explicit declarations authorize the given action without writing a remembered grant.
{ lib, shortcuts, keyboardOnlyRecorders ? [] }:
let
  field = value:
    if value == "" || builtins.stringLength value > 256 || builtins.match ".*[[:cntrl:]].*" value != null
    then throw "Stilra shortcut fields must be 1–256 bytes without control characters"
    else value;
  modifier = name: if name == "Super" then "LOGO" else lib.toUpper name;
  render = app: id: rule:
    let
      required = map modifier rule.requiredModifiers;
      allowed = map modifier rule.allowedModifiers;
      names = required ++ allowed;
      extra = if rule.ignoreAdditionalModifiers then [ "ANY" ] else map (name: "?"+name) allowed;
      key = { Mouse4 = "BTN_SIDE"; Mouse5 = "BTN_EXTRA"; }.${rule.key} or rule.key;
      recorder = lib.optional (builtins.elem app keyboardOnlyRecorders
        && builtins.elem key [ "BTN_SIDE" "BTN_EXTRA" ]) "keyboard-recorder";
      trigger = lib.concatStringsSep "+" (required ++ extra ++ [ key ]);
    in
      if lib.unique names != names || (rule.ignoreAdditionalModifiers && allowed != []) then
        throw "Stilra shortcut ${app}/${id}: modifiers must be distinct and ANY replaces the allowed list"
      else lib.concatStringsSep "\t" (map field [ app id trigger ] ++ recorder) + "\n";
in
lib.concatStrings (lib.mapAttrsToList (app: rules:
  lib.concatStrings (lib.mapAttrsToList (render app) rules)) shortcuts)
