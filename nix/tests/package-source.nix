{ pkgs, baseRust, root, compilerVariant ? false, flagsVariant ? false
, revision ? "vm-test", buildType ? "vmtest", details ? false }:
assert builtins.isPath root;
let
  rust = if compilerVariant then baseRust.overrideAttrs (_: {
    componentSourceTestCompiler = "different-compiler-identity";
  }) else baseRust;
  packaged = import (root + "/nix/packages.nix") { inherit pkgs rust revision buildType; };
  names = [
    "compositor" "wallpaper" "portal" "panel" "notifications" "lock" "osd"
    "files" "greeter" "polkit" "screenshot" "image-viewer" "stilra-task-manager"
    "stilra-profile" "stilra-seek" "stilra-samba-admin"
  ];
  components = pkgs.lib.genAttrs names (name:
    let package = packaged.packages.${name};
    in if flagsVariant then package.overrideAttrs (old: {
      env = old.env // { RUSTFLAGS = "-C force-frame-pointers=yes -C debuginfo=1"; };
    }) else package
  );
  fullSource = pkgs.lib.fileset.toSource {
    inherit root;
    fileset = pkgs.lib.fileset.unions (map (path: root + "/${path}")
      [ "Cargo.toml" "Cargo.lock" "packages" "libs" "tools" ]);
  };
in {
  tools = [ baseRust components.stilra-profile.cargoDeps ];
  snapshot = {
    packages = pkgs.lib.mapAttrs (_: package: {
      source = toString package.src;
      derivation = package.drvPath;
      scope = package.sourceScope;
    } // pkgs.lib.optionalAttrs details {
      inherit (package) postPatch cargoBuildFlags;
    }) components;
  } // pkgs.lib.optionalAttrs details {
    fullSource = toString fullSource;
    cargo = "${baseRust}/bin/cargo";
    rustc = "${baseRust}/bin/rustc";
    vendor = toString components.stilra-profile.cargoDeps;
  };
}
