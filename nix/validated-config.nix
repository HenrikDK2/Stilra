{ pkgs, wm, settings, extraConfig ? "" }:
let
  serialize = import ./serialize.nix { inherit (pkgs) lib; };
  source = pkgs.writeText "stilra-config-source" (serialize settings + extraConfig);
in
pkgs.runCommand "stilra-config" {} ''
  ${wm}/bin/stilra config check ${source}
  cp ${source} "$out"
''
