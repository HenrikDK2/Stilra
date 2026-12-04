{
  description = "Rust desktop environment workspace";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay.url = "github:oxalica/rust-overlay";
    rust-overlay.inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs = { nixpkgs, rust-overlay, ... }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs { inherit system; overlays = [ rust-overlay.overlays.default ]; };
      rust = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
      platform = pkgs.makeRustPlatform { cargo = rust; rustc = rust; };
      # Keep the provisional Smithay backend dependencies together.
      libraries = with pkgs; [
        wayland libxkbcommon libinput seatd systemd libgbm mesa libdrm pixman libGL
      ];
      buildInputs = libraries ++ [ pkgs.wayland-protocols ];
    in {
      devShells.${system}.default = pkgs.mkShell {
        inherit buildInputs;
        packages = with pkgs; [
          rust pkg-config mold foot just hyperfine perf strace bpftrace heaptrack glslang spirv-tools
          dbus wayland-utils wlr-randr grim wtype weston cage cargo-bloat cargo-nextest python3 ruff
          libarchive  # bsdtar: files archive extract and compress flows
          papirus-icon-theme  # panel app icons (GPL-3.0): installed theme on XDG_DATA_DIRS, never vendored
        ];
        DBUS_TEST_SESSION_CONFIG = "${pkgs.dbus}/share/dbus-1/session.conf";
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath libraries + ":/run/opengl-driver/lib";
      };

      packages.${system}.default = platform.buildRustPackage {
        pname = "wm";
        version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;
        src = pkgs.lib.fileset.toSource {
          root = ./.;
          fileset = pkgs.lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./packages ./shared ];
        };
        cargoLock.lockFile = ./Cargo.lock;
        nativeBuildInputs = [ pkgs.pkg-config pkgs.makeWrapper ];
        inherit buildInputs;
        # Portal registration (packages/wm/portal/data, docs/phase1.md Screen sharing).
        postInstall = ''
          install -Dm644 packages/wm/portal/data/wm.portal -t $out/share/xdg-desktop-portal/portals
          install -Dm644 packages/wm/portal/data/wm-portals.conf -t $out/share/xdg-desktop-portal
          service=$out/share/dbus-1/services/org.freedesktop.impl.portal.desktop.wm.service
          install -Dm644 packages/wm/portal/data/org.freedesktop.impl.portal.desktop.wm.service $service
          substituteInPlace $service --replace-fail @bindir@ $out/bin
          # Panel app icons: the default theme is installed, not part of the source tree.
          wrapProgram $out/bin/panel --suffix XDG_DATA_DIRS : ${pkgs.papirus-icon-theme}/share
        '';
      };
    };
}
