{
  description = "Rust desktop environment workspace";

  nixConfig = {
    extra-substituters = [ "https://stilra.cachix.org" ];
    extra-trusted-public-keys = [ "stilra.cachix.org-1:vzsmLN8TjDUunNDfr+DO9liHNcRfMyKD8u4HLycPAlM=" ];
  };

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
          "stilra-profile" "stilra-seek" "stilra-samba-admin" "stilra-share-guard" "stilra-zerotier-import"
          "stilra-wm" "stilra-wallpaper" "stilra-portal" "stilra-panel" "stilra-notifications" "stilra-lock" "stilra-osd" "stilra-files"
          "stilra-polkit" "stilra-vmtest" "desktop" "stilra-greeter" "stilra-screenshot" "stilra-image-viewer" "stilra-task-manager"
        ];
      };
      releaseRust = pkgs: (rust-overlay.lib.mkRustBin {} pkgs).fromRustupToolchainFile ./nix/rust-toolchain-release.toml;
      packagesAt = revision: buildType: extraRustflags: extraCFlags: pkgs: pkgs.callPackage ./nix/packages.nix {
        rust = releaseRust pkgs;
        inherit revision buildType extraRustflags extraCFlags;
      };
      packagesFor = packagesAt (self.rev or self.dirtyRev or "unknown") "release" "" "";
      # The VM test builds with a fixed revision and the vmtest profile (no fat LTO): a commit
      # hash would rebuild every derivation per commit, and fat-LTO release builds take about
      # 17 min on 4 vCPUs. Shipped release binaries stay covered by `just check` and `just build`.
      testPackages = (packagesAt "vm-test" "vmtest" "" "" pkgs).packages;
      inherit (packagesFor pkgs) libraries buildInputs packages appImageReaders;
      # The dev shell's toolchain (nightly Cargo for workspace feature unification); packages use the stable pin.
      rust = (rust-overlay.lib.mkRustBin {} pkgs).fromRustupToolchainFile ./nix/rust-toolchain.toml;
      inherit (packages) desktop compositor;

      mkModule = file: { pkgs, ... }: {
        imports = [ file ];
        _module.args.stilraPackages = pkgs.stilraPackages or (packagesFor pkgs).packages;
      };

    in {
      devShells.${system} = let
        shell = interactive: pkgs.mkShell {
          inherit buildInputs;
          packages = with pkgs; [
            rust bubblewrap pkg-config mold wild sccache just glslang spirv-tools
            dbus libxkbcommon wayland-utils wlr-randr grim wtype cargo-audit cargo-nextest git ruff
            # Rust parser of `bin/agent symbol|around|refs`: the versions the harness pins
            # (.agent-harness/lib/requirements.txt); with others it guesses.
            (python3.withPackages (p: [ p.tree-sitter p.tree-sitter-rust ]))
            glibc.getent # Files ownership choices
            zip unzip # stilra-vmtest guest_evidence builds and reads archives in the sandbox
            mesa zenity kdePackages.kdialog fuzzel wl-clipboard xwayland
            libnotify pulseaudio sound-theme-freedesktop
            papirus-icon-theme  # panel app icons (GPL-3.0): installed theme on XDG_DATA_DIRS, never vendored
            shared-mime-info  # MIME globs Files resolves; packaged Files wraps the same database
            # journey portal_cast_stream_pipewire: private PipeWire and a real stream consumer.
            pipewire wireplumber gst_all_1.gstreamer gst_all_1.gst-plugins-base
          ] ++ appImageReaders ++ lib.optionals interactive [
            foot alacritty chromium firefox weston cage
            hyperfine perf strace bpftrace heaptrack cargo-bloat
          ];
          # The packages' compiler: `stilra-dev check-shipped` checks every program with it.
          STILRA_RELEASE_RUST = "${releaseRust pkgs}";
          DBUS_TEST_SESSION_CONFIG = "${pkgs.dbus}/share/dbus-1/session.conf";
          STILRA_ZIP_BSDTAR = "${pkgs.lib.getBin pkgs.libarchive}/bin/bsdtar";
          STILRA_OPENVPN_AUTH_DIALOG = "${pkgs.networkmanager-openvpn}/libexec/nm-openvpn-auth-dialog";
          JOURNEY_FONTS = "${pkgs.symlinkJoin {
            name = "stilra-journey-fonts";
            paths = [ pkgs.inter pkgs.noto-fonts pkgs.noto-fonts-color-emoji ];
          }}/share/fonts";
          FONTCONFIG_FILE = pkgs.makeFontsConf { fontDirectories = [ pkgs.inter pkgs.noto-fonts pkgs.noto-fonts-color-emoji ]; };
          XCURSOR_PATH = "${packages.sunity-cursors}/share/icons";
          WM_APPS_MESA = "${pkgs.mesa}";
          # `just tables` (stilra-dev tables): sources of the checked-in keysym and filename-fold tables. The UCD
          # is pinned to the Unicode version of libs/platform/os/files/src/filename-fold.bin.
          STILRA_XKBCOMMON_SRC = "${pkgs.libxkbcommon.src}";
          STILRA_UCD = "${pkgs.fetchzip {
            url = "https://www.unicode.org/Public/16.0.0/ucd/UCD.zip";
            sha256 = "1v0nf7mppsbm37xwr9zfpl16ha7dcaxdj70b079igizbwa61h08s";
            stripRoot = false;
          }}";
          # gst-launch-1.0 finds pipewiresrc and the base elements only through this path.
          GST_PLUGIN_SYSTEM_PATH_1_0 = pkgs.lib.makeSearchPath "lib/gstreamer-1.0" [
            pkgs.pipewire pkgs.gst_all_1.gstreamer pkgs.gst_all_1.gst-plugins-base
          ];
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (libraries ++ [ pkgs.vulkan-loader ]) + ":/run/opengl-driver/lib";
          shellHook = ''
            # A seeded target can have profile directories without a cache tag.
            # Cargo fingerprints the checkout-relative linker by absolute path.
            if [ -f .cargo/config.toml ] && grep -Eq '^[[:space:]]*linker[[:space:]]*=[[:space:]]*"tools/scripts/dev/mold-linker"' .cargo/config.toml; then
              : # seed-target would skip this checkout after building its helper.
            elif [ -x tools/scripts/dev/seed-target ] && [ ! -e .target/CACHEDIR.TAG ] &&
               [ ! -e .target/debug ]; then
              tools/scripts/dev/seed-target
            elif [ -f .git ] && [ -d .target/debug/build ]; then
              IFS= read -r worktree_gitdir < .git
              worktree_gitdir=''${worktree_gitdir#gitdir: }
              if [ "$worktree_gitdir/HEAD" -nt .target/.seed-head ]; then
                tools/scripts/dev/seed-target
              fi
            fi
            if [[ $- == *i* ]] && [[ -t 1 ]]; then
              cat <<'STILRA_COMMANDS'

            Stilra development shell

              just doctor           Check tools and dependencies
              just build-dev        Build the development compositor
              just verdict          Build and test affected code
              just gate --changed   Check your change before submitting
              just check-docs       Check documentation
              just stress main      Stress origin/main (3 release runs)
              just stress HEAD --runs 1 -- --rounds 1
                                    Stress the current commit once
              just bench-stress --hidden-workspace
                                    Profile hidden-window retention
              just bench CRATE      Compare a crate's benchmarks with origin/dev
              just --list           See every command

            Stress captures, logs and ZIPs: .target/stress/
            Guides: docs/development/README.md and docs/development/profiling.md

            STILRA_COMMANDS
            fi
          '';
        };
      in {
        default = shell true;
        ci = shell false;
      };

      # Look (gpui) compiles from source: built only on demand (`nix build .#look`), never by the dev shell.
      packages.${system} = packages // { look = lookapp.packages.${system}.default; };
      overlays.default = final: _: { stilraPackages = (packagesFor final).packages; };
      # Overlay builder for downstream tuning (for example `-C target-cpu=x86-64-v3`). The flags
      # reach the dependency layer and every component through one RUSTFLAGS value, so
      # fingerprints stay consistent. Pass plain flags, e.g. "-C target-cpu=x86-64-v3". extraCFlags
      # (e.g. "-march=x86-64-v3") reaches C built by dependencies through NIX_CFLAGS_COMPILE.
      lib.overlayWith = { extraRustflags ? "", extraCFlags ? "" }: final: _: {
        stilraPackages = (packagesAt (self.rev or self.dirtyRev or "unknown") "release" (if extraRustflags == "" then "" else " " + extraRustflags) extraCFlags final).packages;
      };

      homeManagerModules.stilra = mkModule ./nix/modules/home-manager.nix;
      nixosModules.stilra = mkModule ./nix/modules/nixos.nix;

      # The session driver compiles every component on one 4-core runner. CI builds these
      # shards on parallel runners first and imports their outputs (stamped output and debug
      # output, so the stamp derivation is complete) before the driver build, which then only
      # assembles the VM. The shards together are exactly the components the session VM installs.
      # The checks CI builds in the `nixchecks` job (nix-fast-build); the session and shard
      # checks are built by their own jobs.
      ciChecks.${system} = { inherit (self.checks.${system}) config files-archiver greeter-module toplevel-eval; };
      checks.${system} = let
        shard = names: pkgs.linkFarm "vmtest-components" (nixpkgs.lib.concatMap (name: [
          { inherit name; path = testPackages.${name}; }
          { name = "${name}-debug"; path = testPackages.${name}.debug; }
        ]) names);
      in {
        vmtest-components-a = shard [ "lock" "compositor" "stilra-profile" "osd" "portal" ];
        vmtest-components-b = shard [ "files" "polkit" "greeter" ];
        vmtest-components-c = shard [ "panel" "notifications" "image-viewer" "wallpaper" ];
        vmtest-components-d = shard [ "screenshot" "stilra-seek" "stilra-task-manager" "stilra-vmtest" ];
        session = import ./nix/tests/session.nix {
          inherit pkgs;
          packages = testPackages;
          module = { ... }: {
            imports = [ ./nix/modules/nixos.nix ];
            _module.args.stilraPackages = testPackages;
          };
        };
        share = import ./nix/tests/share.nix {
          inherit pkgs;
          packages = testPackages;
          module = { ... }: {
            imports = [ ./nix/modules/nixos.nix ];
            _module.args.stilraPackages = testPackages;
          };
        };
        files-archiver = pkgs.runCommand "files-archiver-check" { } ''
          # Check the installed wrapper inputs independently of the shell's PATH.
          for tool in bsdtar unsquashfs dwarfsextract; do
            PATH=${pkgs.lib.makeBinPath packages.files.runtimeInputs} command -v "$tool"
          done
          touch $out
        '';
        config = import ./nix/checks/config-check.nix { inherit pkgs; wm = compositor; };
        greeter-module = import ./nix/checks/greeter-check.nix {
          inherit nixpkgs pkgs system;
          module = mkModule ./nix/modules/nixos.nix;
          inherit packages;
        };
        toplevel-eval = import ./nix/checks/toplevel-check.nix {
          inherit nixpkgs pkgs system;
          module = mkModule ./nix/modules/nixos.nix;
          inherit packages;
        };
      };
    };
}
