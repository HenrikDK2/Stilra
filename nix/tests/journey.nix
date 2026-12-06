{ pkgs, rust, buildInputs, libraries, launcher, cursors, journeyGtk }:
let
  platform = pkgs.makeRustPlatform { cargo = rust; rustc = rust; };
  bins = platform.buildRustPackage {
    pname = "stilra-journey-tools";
    version = "1";
    src = pkgs.lib.fileset.toSource {
      root = ../../.;
      fileset = pkgs.lib.fileset.unions [ ../../Cargo.toml ../../Cargo.lock ../../packages ../../libs ];
    };
    inherit buildInputs;
    nativeBuildInputs = [ pkgs.pkg-config ];
    cargoLock.lockFile = ../../Cargo.lock;
    cargoBuildFlags = [ "--workspace" "--bins" "--example" "panel-fixtures" "--example" "flow-client" ];
    doCheck = false;
    postInstall = ''
      install -Dm755 "$(find target -path '*/release/examples/panel-fixtures' -print -quit)" \
        "$out/bin/examples/panel-fixtures"
      install -Dm755 "$(find target -path '*/release/examples/flow-client' -print -quit)" \
        "$out/bin/examples/flow-client"
    '';
  };
  consumer = pkgs.runCommandCC "journey-share-consumer" {
    nativeBuildInputs = [ pkgs.pkg-config ];
    buildInputs = [ pkgs.pipewire ];
  } ''
    mkdir -p "$out/bin"
    $CC ${../../scripts/bench/share_real_consumer.c} -o "$out/bin/share-consumer" $(pkg-config --cflags --libs libpipewire-0.3)
  '';
  source = pkgs.lib.fileset.toSource {
    root = ../../.;
    fileset = pkgs.lib.fileset.unions [
      ../../scripts ../../packages/wm/wm-portal/data ../../packages/file-manager/files/data
      ../../packages/wm/stilra-profile ../../libs/support/profile
    ];
  };
  python = pkgs.python3.withPackages (p: [ p.jeepney ]);
  fonts = [ pkgs.inter pkgs.noto-fonts pkgs.dejavu_fonts.minimal ];
  fontConfig = pkgs.writeText "journey-fonts.conf" ''
    <?xml version="1.0"?>
    <!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
    <fontconfig>
      <include>${pkgs.makeFontsConf { fontDirectories = fonts; impureFontDirectories = [ ]; }}</include>
      <cachedir>${pkgs.makeFontsCache { fontDirectories = fonts; }}</cachedir>
    </fontconfig>
  '';
  terminal = pkgs.writeShellScriptBin "alacritty" ''
    # Avoid LLVM shader compilation inside TCG. Keep Alacritty's EGL path.
    export GALLIUM_DRIVER=softpipe
    exec ${pkgs.alacritty}/bin/alacritty -v "$@"
  '';
  dialog = pkgs.writeShellScriptBin "zenity" ''
    # GTK can paint this text dialog directly without a second software GPU.
    export GSK_RENDERER=cairo GTK_A11Y=none
    exec ${pkgs.zenity}/bin/zenity "$@"
  '';
  look = pkgs.writeShellScriptBin "lookapp" ''
    # Compile LookApp's first pipelines without LLVM optimization under TCG.
    export GALLIVM_PERF=nopt
    exec ${launcher}/bin/lookapp "$@"
  '';
  path = pkgs.lib.makeBinPath (with pkgs; [
    python look consumer bubblewrap terminal firefox foot fuzzel grim wl-clipboard dialog kdePackages.kdialog xwayland journeyGtk
    bash coreutils gnugrep gnutar gzip gawk dbus pipewire wireplumber libarchive libxkbcommon squashfs-tools glib vulkan-tools glibc.getent
  ]);
in pkgs.writeShellScript "guest-journey" ''
  set -eu
  if [ "''${1-}" = presentation ]; then
    exec ${bins}/bin/examples/flow-client 120 presentation kms
  fi

  root=$(mktemp -d "$HOME/guest-journey.XXXXXXXX")
  trap 'rm -rf "$root"' EXIT
  cd "$root"
  cp -r ${source}/scripts ${source}/packages ${source}/libs .
  chmod -R u+w scripts packages libs
  export PATH=${path}
  export PYTHONPATH=${pkgs.python3Packages.jeepney}/${pkgs.python3.sitePackages}
  export JOURNEY_FONTS=${pkgs.symlinkJoin { name = "stilra-journey-fonts"; paths = fonts; }}/share/fonts
  export STILRA_OPENVPN_AUTH_DIALOG=${pkgs.networkmanager-openvpn}/libexec/nm-openvpn-auth-dialog
  export XCURSOR_PATH=${cursors}/share/icons
  # Workers have private caches. Reuse the read-only cache for guest store fonts.
  export FONTCONFIG_FILE=${fontConfig}
  export WM_APPS_MESA=${pkgs.mesa}
  export LD_LIBRARY_PATH=${pkgs.lib.makeLibraryPath (libraries ++ [ pkgs.vulkan-loader ])}
  export XDG_DATA_DIRS=${pkgs.papirus-icon-theme}/share:${pkgs.shared-mime-info}/share:${pkgs.gsettings-desktop-schemas}/share
  export XDG_DESKTOP_PORTAL_LIBEXEC=${pkgs.xdg-desktop-portal}/libexec
  export JOURNEY_WORKERS=1 JOURNEY_GPU=cpu
  # TCG runs both the compositor and lavapipe on emulated CPUs.
  export JOURNEY_TIMEOUT_SCALE=8 WM_TEST_TIME_SCALE=8
  if ! scripts/dev/sandbox env VK_DRIVER_FILES=${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.x86_64.json \
      vulkaninfo --summary >"$root/vulkan.log" 2>&1 ||
      ! grep -q 'deviceName.*llvmpipe' "$root/vulkan.log"; then
    echo "Vulkan guest cases require the lavapipe device"
    cat "$root/vulkan.log"
    exit 1
  fi
  export JOURNEY_RENDERERS=software,vulkan
  python3 scripts/journey/host.py ${bins}/bin "$@"
''
