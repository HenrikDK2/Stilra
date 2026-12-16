{ pkgs, baseRust, root, compilerVariant ? false, flagsVariant ? false
, revision ? "vm-test", buildType ? "vmtest", details ? false }:
assert builtins.isPath root;
let
  rust = if compilerVariant then baseRust.overrideAttrs (_: {
    componentSourceTestCompiler = "different-compiler-identity";
  }) else baseRust;
  packaged = import (root + "/nix/packages.nix") {
    inherit pkgs rust revision buildType;
    extraRustflags = if flagsVariant then " -C debuginfo=1" else "";
  };
  # Compare discovered Rust packages with the independent test inventory in Python.
  names = builtins.attrNames (pkgs.lib.filterAttrs (_: pkg: pkg ? sourceScope) packaged.packages);
  components = pkgs.lib.genAttrs names (name: packaged.packages.${name});
  fullSource = pkgs.lib.fileset.toSource {
    inherit root;
    fileset = pkgs.lib.fileset.unions (map (path: root + "/${path}")
      [ "Cargo.toml" "Cargo.lock" "packages" "libs" "tools" ]);
  };
in {
  tools = [ baseRust components.stilra-profile.unstamped.cargoDeps ];
  snapshot = {
    packages = pkgs.lib.mapAttrs (_: package: {
      source = toString package.unstamped.src;
      # Compilation identity: the revision stamp is a later step and never enters it.
      derivation = package.unstamped.drvPath;
      stamped = package.drvPath;
      scope = package.sourceScope;
    } // pkgs.lib.optionalAttrs details {
      inherit (package.unstamped) postPatch cargoBuildFlags;
    }) components;
  } // pkgs.lib.optionalAttrs details {
    fullSource = toString fullSource;
    cargo = "${baseRust}/bin/cargo";
    rustc = "${baseRust}/bin/rustc";
    vendor = toString components.stilra-profile.unstamped.cargoDeps;
  };
}
