{
  description = "Rust desktop environment workspace";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay.url = "github:oxalica/rust-overlay";
    rust-overlay.inputs.nixpkgs.follows = "nixpkgs";
    lookapp.url = "github:kunkka19xx/look/1e7318089b0f2b6ad1ec373114cda61948daf79c";
  };

  outputs = { self, nixpkgs, rust-overlay, lookapp, ... }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs {
        inherit system;
        config.allowUnfreePredicate = pkg: builtins.elem (nixpkgs.lib.getName pkg) [
          "stilra-profile" "stilra-seek"
          "wm" "wallpaper" "wm-portal" "panel" "notifications" "lock" "osd" "files" "polkit" "desktop" "stilra-greeter" "screenshot" "image-viewer"
        ];
      };
      packagesFor = pkgs: pkgs.callPackage ./nix/packages.nix {
        rust = (rust-overlay.lib.mkRustBin {} pkgs).fromRustupToolchainFile ./nix/rust-toolchain.toml;
        revision = self.rev or self.dirtyRev or "unknown";
      };
      inherit (packagesFor pkgs) rust libraries buildInputs packages;
      inherit (packages) desktop compositor;
      journeyGtk = pkgs.runCommandCC "journey-minimize" {
        nativeBuildInputs = [ pkgs.pkg-config ];
        buildInputs = [ pkgs.gtk4 ];
      } ''
        mkdir -p "$out/bin"
        $CC ${./scripts/journey/minimize_client.c} -o "$out/bin/journey-minimize" $(pkg-config --cflags --libs gtk4)
      '';

      mkModule = file: { pkgs, ... }: {
        imports = [ file ];
        _module.args.stilraPackages = pkgs.stilraPackages or (packagesFor pkgs).packages;
      };

      # `nix run .#nested`: the whole desktop nested in a window on the current session.
      # wm finds panel on PATH; wallpaper and wm-portal sit next to it.
      nested = pkgs.writeShellScriptBin "stilra-nested" ''
        export PATH=${desktop}/bin:${pkgs.dbus}/bin:$PATH
        export XDG_DATA_DIRS="${desktop}/share:''${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
        exec ${pkgs.python3}/bin/python3 ${./scripts/dev/desktop} --wm ${desktop}/bin/wm "$@"
      '';
    in {
      devShells.${system}.default = let
        flowClippy = pkgs.writeShellScriptBin "cargo-clippy" ''
          # Match flow-build's Cargo fingerprint for host tools.
          profile=
          profile_option=
          for arg do
            case "$arg" in
              --) break ;;
              --profile=flow) profile=flow; break ;;
              flow)
                if [ "$profile_option" = --profile ]; then
                  profile=flow
                  break
                fi
                ;;
            esac
            profile_option=$arg
          done
          if [ "$profile" = flow ] && [ "$1" = clippy ]; then
            shift
            set -- clippy --config "target.x86_64-unknown-linux-gnu.linker='mold-linker'" "$@"
          fi
          exec ${rust}/bin/cargo-clippy "$@"
        '';
      in pkgs.mkShell {
        inherit buildInputs;
        packages = with pkgs; [
          rust bubblewrap pkg-config mold foot just hyperfine perf strace bpftrace heaptrack glslang spirv-tools
          (writeShellScriptBin "mold-linker" (builtins.readFile ./scripts/dev/mold-linker))
          dbus libxkbcommon wayland-utils wlr-randr grim wtype weston cage cargo-bloat cargo-nextest python3 ruff
          libarchive  # bsdtar: files archive extract and compress flows
          glibc.getent # Files ownership choices
          squashfs-tools # Files AppImage icons and journey fixture preparation
          dwarfs # DwarFS AppImages: Files icons and journey fixtures
          mesa alacritty chromium firefox zenity kdePackages.kdialog fuzzel wl-clipboard xwayland
          libnotify mako pulseaudio sound-theme-freedesktop
          papirus-icon-theme  # panel app icons (GPL-3.0): installed theme on XDG_DATA_DIRS, never vendored
          shared-mime-info  # MIME globs Files resolves; packaged Files wraps the same database
          # `just share-real`: private PipeWire, portal frontend and real stream consumers.
          pipewire wireplumber xdg-desktop-portal gst_all_1.gstreamer gst_all_1.gst-plugins-base
          python3Packages.jeepney python3Packages.cryptography journeyGtk
        ];
        DBUS_TEST_SESSION_CONFIG = "${pkgs.dbus}/share/dbus-1/session.conf";
        STILRA_OPENVPN_AUTH_DIALOG = "${pkgs.networkmanager-openvpn}/libexec/nm-openvpn-auth-dialog";
        JOURNEY_FONTS = "${pkgs.symlinkJoin {
          name = "stilra-journey-fonts";
          paths = [ pkgs.inter pkgs.noto-fonts ];
        }}/share/fonts";
        FONTCONFIG_FILE = pkgs.makeFontsConf { fontDirectories = [ pkgs.inter pkgs.noto-fonts ]; };
        XCURSOR_PATH = "${packages.sunity-cursors}/share/icons";
        WM_APPS_MESA = "${pkgs.mesa}";
        XDG_DESKTOP_PORTAL_LIBEXEC = "${pkgs.xdg-desktop-portal}/libexec";
        # gst-launch-1.0 finds pipewiresrc and the base elements only through this path.
        GST_PLUGIN_SYSTEM_PATH_1_0 = pkgs.lib.makeSearchPath "lib/gstreamer-1.0" [
          pkgs.pipewire pkgs.gst_all_1.gstreamer pkgs.gst_all_1.gst-plugins-base
        ];
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (libraries ++ [ pkgs.vulkan-loader ]) + ":/run/opengl-driver/lib";
        shellHook = ''
          export PATH=${flowClippy}/bin:$PATH
          # A seeded target can have profile directories without a cache tag.
          if [ -f scripts/dev/seed-target.py ] && [ ! -e .target/CACHEDIR.TAG ] &&
             [ ! -e .target/flow ] && [ ! -e .target/debug ]; then
            python3 scripts/dev/seed-target.py
          elif [ -f .git ] && [ -d .target/flow/build ]; then
            IFS= read -r worktree_gitdir < .git
            worktree_gitdir=''${worktree_gitdir#gitdir: }
            if [ "$worktree_gitdir/HEAD" -nt .target/.seed-head ]; then
              python3 scripts/dev/seed-target.py
            fi
          fi
        '';
      };

      # Look (gpui) compiles from source: built only on demand (`nix build .#look`), never by the dev shell.
      packages.${system} = packages // { look = lookapp.packages.${system}.default; };
      overlays.default = final: _: { stilraPackages = (packagesFor final).packages; };

      homeManagerModules.stilra = mkModule ./nix/home-manager.nix;
      nixosModules.stilra = mkModule ./nix/nixos.nix;

      checks.${system} = {
        session = import ./nix/tests/session.nix {
          inherit pkgs packages;
          module = self.nixosModules.stilra;
          suite = import ./nix/tests/journey.nix {
            inherit pkgs rust buildInputs libraries journeyGtk compositor;
            filesRuntime = packages.files-runtime;
            cursors = packages.sunity-cursors;
          };
        };
        files-archiver = pkgs.runCommand "files-archiver-check" { } ''
          # Compress and Extract probe the archiver on PATH; the installed wrapper must supply it.
          PATH=${pkgs.lib.makeBinPath packages.files.runtimeInputs} command -v bsdtar
          touch $out
        '';
        config = import ./nix/config-check.nix { inherit pkgs; wm = compositor; };
        greeter-module = import ./nix/greeter-check.nix {
          inherit nixpkgs pkgs system;
          module = mkModule ./nix/nixos.nix;
          inherit packages;
        };
      };

      apps.${system}.nested = {
        type = "app";
        program = "${nested}/bin/stilra-nested";
        meta.description = "Run the Stilra desktop nested in a window";
      };
    };
}
