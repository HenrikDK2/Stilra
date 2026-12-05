{
  description = "Rust desktop environment workspace";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay.url = "github:oxalica/rust-overlay";
    rust-overlay.inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs = { self, nixpkgs, rust-overlay, ... }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs { inherit system; overlays = [ rust-overlay.overlays.default ]; };
      rust = pkgs.rust-bin.fromRustupToolchainFile ./nix/rust-toolchain.toml;
      platform = pkgs.makeRustPlatform { cargo = rust; rustc = rust; };
      # Keep the provisional Smithay backend dependencies together.
      libraries = with pkgs; [
        wayland libxkbcommon libinput seatd systemd libgbm mesa libdrm pixman libGL
      ];
      buildInputs = libraries ++ [ pkgs.wayland-protocols ];

      version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;
      # Every package sees the whole workspace but compiles only its own crates.
      src = pkgs.lib.fileset.toSource {
        root = ./.;
        fileset = pkgs.lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./packages ./libs ];
      };

      # One installable component: builds `crates` (cargo -p names) and nothing else.
      # Tests run through `just check`, never inside a nix build.
      component = { pname, crates, inputs ? [ ], postInstall ? "" }:
        platform.buildRustPackage {
          inherit pname version src postInstall;
          cargoLock.lockFile = ./Cargo.lock;
          cargoBuildFlags = pkgs.lib.concatMap (crate: [ "-p" crate ]) crates;
          doCheck = false;
          nativeBuildInputs = [ pkgs.pkg-config pkgs.makeWrapper ];
          buildInputs = inputs;
        };

      # The compositor and the programs it ships: wallpaper, output calibration and the
      # screen sharing portal backend (wm-portal, optional at runtime).
      wm = component {
        pname = "wm";
        crates = [ "wm" "wm-wallpaper" "wm-calibrate" "wm-portal" ];
        inputs = buildInputs;
        # Portal registration (packages/portals/wm/wm-portal/data, docs/phase1.md Screen sharing).
        postInstall = ''
          install -Dm644 packages/portals/wm/wm-portal/data/wm.portal -t $out/share/xdg-desktop-portal/portals
          install -Dm644 packages/portals/wm/wm-portal/data/wm-portals.conf -t $out/share/xdg-desktop-portal
          service=$out/share/dbus-1/services/org.freedesktop.impl.portal.desktop.wm.service
          install -Dm644 packages/portals/wm/wm-portal/data/org.freedesktop.impl.portal.desktop.wm.service $service
          substituteInPlace $service --replace-fail @bindir@ $out/bin
        '';
      };

      panel = component {
        pname = "panel";
        crates = [ "panel" ];
        # The default icon theme is installed, not part of the source tree.
        postInstall = ''
          wrapProgram $out/bin/panel --suffix XDG_DATA_DIRS : ${pkgs.papirus-icon-theme}/share
        '';
      };

      # Lock screen and its logind watcher. Checks passwords through the system's setuid
      # `unix_chkpwd` (NixOS: security.pam.services.<name> or security.wrappers.unix_chkpwd).
      lock = component {
        pname = "lock";
        crates = [ "lock" ];
      };

      # On-screen indicators and power menu.
      osd = component { pname = "osd"; crates = [ "osd" ]; };

      # Planned file manager: add once packages/apps/files exists and builds.
      # files = component { pname = "files"; crates = [ "files" ]; };

      components = { inherit wm panel lock osd; };

      desktop = pkgs.symlinkJoin {
        name = "desktop-${version}";
        paths = builtins.attrValues components;
      };

      # `nix run .#nested`: the whole desktop nested in a window on the current session.
      # wm finds panel on PATH; wallpaper and wm-portal sit next to it.
      nested = pkgs.writeShellScriptBin "stilra-nested" ''
        export PATH=${desktop}/bin:${pkgs.dbus}/bin:$PATH
        exec ${pkgs.python3}/bin/python3 ${./scripts/dev/desktop} --wm ${desktop}/bin/wm "$@"
      '';
    in {
      devShells.${system}.default = pkgs.mkShell {
        inherit buildInputs;
        packages = with pkgs; [
          rust pkg-config mold foot just hyperfine perf strace bpftrace heaptrack glslang spirv-tools
          dbus wayland-utils wlr-randr grim wtype weston cage cargo-bloat cargo-nextest python3 ruff
          libarchive  # bsdtar: files archive extract and compress flows
          papirus-icon-theme  # panel app icons (GPL-3.0): installed theme on XDG_DATA_DIRS, never vendored
          # `just share-real`: private PipeWire, portal frontend and real stream consumers.
          pipewire wireplumber xdg-desktop-portal gst_all_1.gstreamer gst_all_1.gst-plugins-base
          python3Packages.jeepney
        ];
        DBUS_TEST_SESSION_CONFIG = "${pkgs.dbus}/share/dbus-1/session.conf";
        XDG_DESKTOP_PORTAL_LIBEXEC = "${pkgs.xdg-desktop-portal}/libexec";
        # gst-launch-1.0 finds pipewiresrc and the base elements only through this path.
        GST_PLUGIN_SYSTEM_PATH_1_0 = pkgs.lib.makeSearchPath "lib/gstreamer-1.0" [
          pkgs.pipewire pkgs.gst_all_1.gstreamer pkgs.gst_all_1.gst-plugins-base
        ];
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath libraries + ":/run/opengl-driver/lib";
      };

      packages.${system} = components // {
        inherit desktop;
        default = desktop;
      };

      apps.${system}.nested = {
        type = "app";
        program = "${nested}/bin/stilra-nested";
        meta.description = "Run the Stilra desktop nested in a window";
      };
    };
}
