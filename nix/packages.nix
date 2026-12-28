{ pkgs, rust, revision ? "unknown", buildType ? "release", extraRustflags ? "", extraCFlags ? "" }:
let
  license = {
    fullName = "PolyForm Noncommercial License 1.0.0";
    spdxId = "PolyForm-Noncommercial-1.0.0";
    url = "https://polyformproject.org/licenses/noncommercial/1.0.0";
    free = false;
    redistributable = true;
  };

  # The revision never enters compilation: every build compiles a fixed-width
  # placeholder (stilra-log trims it at runtime) and `stamp` writes the revision
  # into a copy of the finished output. A commit therefore rebuilds only the cheap
  # stamp step, never Rust, while the reported revision stays exact.
  stampWidth = 64;
  pad = text: text + pkgs.lib.concatStrings (pkgs.lib.replicate (stampWidth - builtins.stringLength text) " ");
  placeholder = pkgs.lib.fixedWidthString stampWidth "~" "STILRA-BUILD-COMMIT-PLACEHOLDER";
  stampedRevision =
    assert pkgs.lib.assertMsg (builtins.match "[A-Za-z0-9._-]{1,${toString stampWidth}}" revision != null)
      "revision must be 1 to ${toString stampWidth} characters of [A-Za-z0-9._-]: ${revision}";
    pad revision;
  platform = pkgs.makeRustPlatform { cargo = rust; rustc = rust; };
  # Keep the provisional Smithay backend dependencies together.
  libraries = with pkgs; [
    wayland libxkbcommon libinput seatd systemd libgbm mesa libdrm pixman libGL
  ];
  buildInputs = libraries ++ [ pkgs.wayland-protocols ];

  version = (builtins.fromTOML (builtins.readFile ../Cargo.toml)).workspace.package.version;
  toolchainClosure = pkgs.writeClosure [ rust ];
  sourceFor = import ./lib/component-source.nix { inherit (pkgs) lib; };

  desktopEntry = directory: name:
    ''install -Dm644 "${directory}/${name}.desktop" "$out/share/applications/${name}.desktop"'';

  # Every crate a component builds. The dependency layer compiles all of them as
  # empty stubs, so third-party crates compile once for all components.
  workspaceCrates = [
    "stilra-wm" "wm-session" "stilra-wallpaper" "stilra-portal" "stilra-panel" "stilra-lock" "stilra-osd"
    "stilra-polkit" "stilra-greeter" "stilra-files" "stilra-samba-admin" "stilra-share-guard"
    "stilra-screenshot" "stilra-image-viewer" "stilra-task-manager" "stilra-seek"
    "stilra-profile" "stilra-notifications-daemon" "stilra-zerotier-import" "stilra-vmtest"
  ];
  # Attributes shared by the dependency layer and every component, so Cargo's
  # fingerprints (profile, flags, toolchain, native inputs) agree and dependency
  # artifacts are reused.
  compileCommon = {
    inherit version buildType;
    cargoLock.lockFile = ../Cargo.lock;
    doCheck = false;
    # Line tables keep backtraces and perf symbolization; full debug info
    # (debug = 2) costs build time and cache space. `strip` stays off in Cargo so
    # Nix's separateDebugInfo still receives the line tables in the debug output.
    CARGO_PROFILE_RELEASE_DEBUG = "line-tables-only";
    RUSTFLAGS = "-C force-frame-pointers=yes" + extraRustflags;
    nativeBuildInputs = [ pkgs.pkg-config pkgs.makeWrapper pkgs.removeReferencesTo pkgs.zstd ];
    buildInputs = buildInputs;
  } // pkgs.lib.optionalAttrs (extraCFlags != "") {
    # C compiled by build scripts (the cc crate, e.g. wayland-backend) goes through the Nix
    # compiler wrapper, which applies NIX_CFLAGS_COMPILE to every invocation.
    NIX_CFLAGS_COMPILE = extraCFlags;
  };
  # Executables cargo leaves in a profile directory (never build scripts or dependencies).
  profileExecutables = ''find target -mindepth 2 -maxdepth 3 -type f -executable -not -name '*.so' \
      -not -path '*/deps/*' -not -path '*/build/*' -not -path '*/.fingerprint/*' -not -path '*/incremental/*' '';
  # Third-party dependencies of every component, compiled once from stub workspace
  # members. Only Cargo.lock, manifests, the toolchain and flags change it. Build-only.
  cargoArtifacts =
    let source = sourceFor { crates = []; stubBody = "fn main() {}"; libStubBody = ""; };
    # A full-source fallback has no stubs. Let each component build from
    # scratch instead of treating real binaries as dependency placeholders.
    in if !source.scope.filtered then null else platform.buildRustPackage (compileCommon // {
      pname = "stilra-dependencies";
      inherit (source) src postPatch;
      cargoBuildFlags = pkgs.lib.concatMap (crate: [ "-p" crate ]) workspaceCrates;
      # Each component keeps the features its own build selects, never the union.
      CARGO_RESOLVER_FEATURE_UNIFICATION = "package";
      dontFixup = true;
      installPhase = ''
        mkdir -p "$out"
        # Stub executables, recorded so a component can prove it never installs one.
        ${profileExecutables} -exec sha256sum '{}' + | cut -d' ' -f1 | sort -u > "$out/stub-executables.sha256"
        test -s "$out/stub-executables.sha256"
        tar -cf - target | zstd -T"$NIX_BUILD_CORES" -3 -o "$out/target.tar.zst"
      '';
    });
  # Unpack the dependency artifacts; sources are touched so Cargo rebuilds the
  # real workspace crates over the stubs.
  restoreArtifacts = pkgs.lib.optionalString (cargoArtifacts != null) ''
    tar --zstd -xf ${cargoArtifacts}/target.tar.zst
    # The layer's stub executables must never be installed: cargo's install hook copies
    # every executable in the profile directory, and a stub exits 0 without running.
    ${profileExecutables} -delete
    # Artifacts must postdate the freshly copied vendor directory (build scripts
    # rerun when their inputs are newer) and predate the real workspace sources.
    find target -exec touch {} +
    sleep 1
    find . -path ./target -prune -o -type f -exec touch {} +
  '';

  # One installable component: builds `crates` (cargo -p names) and nothing else.
  # Tests run through `just check`, never inside a nix build.
  # `compile` adds compile-time attributes (tool paths the binaries embed); `relink`
  # maps a revision-independent path embedded at compile time to its stamped output.
  component = { pname, crates, inputs ? [ ], resources ? [], postInstall ? "", passthru ? {}
              , compile ? {}, relink ? [] }:
    assert pkgs.lib.assertMsg (pkgs.lib.all (crate: builtins.elem crate workspaceCrates) crates)
      "${pname}: add its crates to workspaceCrates";
    let
      source = sourceFor { inherit crates resources; };
      unstamped = platform.buildRustPackage (compileCommon // {
        inherit pname;
        # Fails the build when an installed binary is byte-identical to a dependency-layer stub.
        postInstall = ''
          install -Dm644 ${../LICENSE.md} "$out/share/licenses/${pname}/LICENSE.md"
        '' + pkgs.lib.optionalString (cargoArtifacts != null) ''
          test -s ${cargoArtifacts}/stub-executables.sha256
          for installed in "$out"/bin/*; do
            if [ -f "$installed" ] && grep -qxF "$(sha256sum "$installed" | cut -d' ' -f1)" ${cargoArtifacts}/stub-executables.sha256; then
              echo "$installed is an empty stub from the dependency layer" >&2
              exit 1
            fi
          done
        '' + postInstall;
        inherit (source) src postPatch;
        passthru = passthru // { inherit cargoArtifacts; sourceScope = source.scope // {
          inherit crates;
          runtimeInputs = map pkgs.lib.getName (passthru.runtimeInputs or []);
          installReferences = builtins.attrNames (builtins.getContext postInstall);
        }; };
        STILRA_BUILD_COMMIT = placeholder;
        cargoBuildFlags = pkgs.lib.concatMap (crate: [ "-p" crate ]) crates;
        separateDebugInfo = true;
        buildInputs = inputs;
        # Panic locations and debug strings name toolchain store paths; the binaries
        # never run from them. Cut each toolchain path from the runtime closure.
        postFixup = ''
          for toolchain in $(grep -E '^/nix/store/[a-z0-9]{32}-(rust|clippy|cargo)' ${toolchainClosure}); do
            find "$out" -type f -exec remove-references-to -t "$toolchain" '{}' +
          done
        '';
        meta = { inherit license; };
      } // builtins.removeAttrs compile [ "preBuild" ] // {
        preBuild = restoreArtifacts + (compile.preBuild or "");
      });
    in stamp unstamped relink;

  # Copy the finished output, relocate its own path, write the revision and point
  # compile-time references at their stamped counterparts. The names are equal, so
  # every replaced store path keeps its length.
  stamp = unstamped: relink:
    pkgs.runCommand unstamped.name {
      outputs = [ "out" "debug" ];
      inherit (unstamped) meta;
      passthru = unstamped.passthru // { inherit unstamped; };
    } ''
      cp -a ${unstamped} "$out"
      chmod -R u+w "$out"
      # Only binaries linking stilra-log carry the placeholder (and report a revision).
      sites=$(grep -rlaF -e ${placeholder} "$out" || true)
      for site in $sites; do sed -i "s|${placeholder}|${stampedRevision}|g" "$site"; done
      replace() {
        test "''${#1}" = "''${#2}"
        for file in $(grep -rlaF -e "$1" "$out" || true); do sed -i "s|$1|$2|g" "$file"; done
        if grep -rqaF -e "$1" "$out"; then echo "$1 remains in $out" >&2; exit 1; fi
      }
      replace ${unstamped} "$out"
      ${pkgs.lib.concatMapStrings (pair: "replace ${pair.from} ${pair.to}\n") relink}
      while IFS= read -r -d "" link; do
        target=$(readlink "$link")
        case "$target" in
          ${unstamped}*) ln -sfn "$out''${target#${unstamped}}" "$link" ;;
        esac
      done < <(find "$out" -type l -print0)
      mkdir -p "$debug/lib/debug"
      ln -s ${unstamped.debug}/lib/debug/.build-id "$debug/lib/debug/.build-id"
    '';

  sunity-cursors = pkgs.callPackage ./sunity-cursors.nix {};
  cursorEnvironment = pkgs.lib.escapeShellArg ''
    export XCURSOR_THEME="''${XCURSOR_THEME:-Sunity-cursors}"
    export XCURSOR_SIZE="''${XCURSOR_SIZE:-24}"
    if [ -z "''${XCURSOR_PATH:-}" ]; then
      cursorDataDirs="''${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
      export XCURSOR_PATH="''${XDG_DATA_HOME:-$HOME/.local/share}/icons:$HOME/.icons:''${cursorDataDirs//:/\/icons:}/icons:/usr/share/pixmaps"
    fi
    # The bundled default theme is always the last root: a sourced profile (greetd's
    # greeter user) sets XCURSOR_PATH to profiles that do not carry it.
    case ":$XCURSOR_PATH:" in
      *":${sunity-cursors}/share/icons:"*) ;;
      *) export XCURSOR_PATH="$XCURSOR_PATH:${sunity-cursors}/share/icons" ;;
    esac
  '';
  profileEnvironment = pkgs.lib.escapeShellArg ''
    if [ -z "''${STILRA_PROFILE+x}" ] || [ -z "''${STILRA_SEEK+x}" ]; then
      for vars in "''${XDG_STATE_HOME:-$HOME/.local/state}"/nix/profile/etc/profile.d/hm-session-vars.sh \
                  "$HOME/.nix-profile/etc/profile.d/hm-session-vars.sh" \
                  "/etc/profiles/per-user/$(id -un)/etc/profile.d/hm-session-vars.sh"; do
        if [ -r "$vars" ]; then
          {
            IFS= read -r -d "" hmProfile
            IFS= read -r -d "" hmSeek
          } < <(unset __HM_SESS_VARS_SOURCED; . "$vars"; printf '%s\0%s\0' "''${STILRA_PROFILE-}" "''${STILRA_SEEK-}")
          if [ -z "''${STILRA_PROFILE+x}" ] && [ -n "$hmProfile" ]; then export STILRA_PROFILE="$hmProfile"; fi
          if [ -z "''${STILRA_SEEK+x}" ] && [ -n "$hmSeek" ]; then export STILRA_SEEK="$hmSeek"; fi
          break
        fi
      done
    fi
  '';

  # Unwrapped clients (including AppImages) need the session icons and GTK fallbacks too.
  sessionIcons = pkgs.lib.makeSearchPath "share" [
    pkgs.papirus-icon-theme pkgs.adwaita-icon-theme pkgs.hicolor-icon-theme
  ];

  zstdLibrary = "${pkgs.zstd.out}/lib/libzstd.so.1";

  compositor = component {
    pname = "stilra-wm";
    crates = [ "stilra-wm" "wm-session" ];
    inputs = buildInputs;
    resources = [ "libs/services/desktop/data/stilra.desktop" "libs/services/desktop/data/stilra-session.target" ];
    passthru.providedSessions = [ "stilra" ];
    postInstall = ''
      install -Dm644 libs/services/desktop/data/stilra.desktop "$out/share/wayland-sessions/stilra.desktop"
      install -Dm644 libs/services/desktop/data/stilra-session.target "$out/lib/systemd/user/stilra-session.target"
      wrapProgram "$out/bin/stilra-wm" --run ${cursorEnvironment} \
        --prefix PATH : ${pkgs.lib.makeBinPath [ pkgs.libxkbcommon pkgs.xwayland ]} \
        --suffix PATH : ${pkgs.lib.makeBinPath [ pkgs.libnotify ]}
      # `stilra config check` compiles named keyboard layouts with xkbcli.
      wrapProgram "$out/bin/stilra" --prefix PATH : ${pkgs.lib.makeBinPath [ pkgs.libxkbcommon ]}
      # The NixOS capability wrapper execs the unwrapped compositor with an AT_SECURE-cleaned
      # environment: the session passes its PATH and cursor settings. The binary records its
      # libraries (STILRA_VULKAN_LOADER, STILRA_ZSTD_LIBRARY): programs it starts would
      # inherit an LD_LIBRARY_PATH.
      wrapProgram "$out/bin/stilra-session" \
        --prefix PATH : ${pkgs.lib.makeBinPath [ pkgs.libxkbcommon pkgs.xwayland ]} \
        --prefix PATH : ${pkgs.lib.makeBinPath [ pkgs.coreutils pkgs.dbus pkgs.systemd pkgs.libnotify ]} \
        --run ${cursorEnvironment} --run ${profileEnvironment} \
        --run 'export XDG_DATA_DIRS="''${XDG_DATA_DIRS:-/usr/local/share:/usr/share}:${sessionIcons}"'
    '';
    # Compiled against the revision-independent lock; the stamp swaps in the stamped one.
    compile.STILRA_LOCK_RECOVERY = "${lock.unstamped}/bin/stilra-lock";
    compile.STILRA_VULKAN_LOADER = "${pkgs.vulkan-loader}/lib/libvulkan.so.1";
    compile.STILRA_ZSTD_LIBRARY = zstdLibrary;
    relink = [ { from = "${lock.unstamped}"; to = "${lock}"; } ];
  };

  wallpaper = component { pname = "stilra-wallpaper"; crates = [ "stilra-wallpaper" ]; };

  portal = component {
    pname = "stilra-portal";
    crates = [ "stilra-portal" ];
    # Portal registration (packages/stilra-wm/portal/data, docs/usage/capture.md Screen sharing).
    postInstall = ''
      install -Dm644 packages/stilra-wm/portal/data/wm.portal -t $out/share/xdg-desktop-portal/portals
      install -Dm644 packages/stilra-wm/portal/data/wm-portals.conf -t $out/share/xdg-desktop-portal
      service=$out/share/dbus-1/services/org.freedesktop.impl.portal.desktop.wm.service
      install -Dm644 packages/stilra-wm/portal/data/org.freedesktop.impl.portal.desktop.wm.service $service
      substituteInPlace $service --replace-fail @bindir@ $out/bin
    '';
  };

  wm = pkgs.symlinkJoin {
    name = "stilra-wm-${version}";
    paths = [ compositor wallpaper portal stilra-profile ];
    meta = { inherit license; };
    nativeBuildInputs = [ pkgs.makeWrapper ];
    postBuild = ''
      wrapProgram "$out/bin/stilra-wm" --prefix PATH : "$out/bin"
    '';
  };

  panelFonts = "${pkgs.inter}/share:${pkgs.noto-fonts-color-emoji}/share";
  appImageReaders = [ pkgs.squashfs-tools pkgs.dwarfs pkgs.libarchive ];

  panel = component {
    pname = "stilra-panel";
    crates = [ "stilra-panel" ];
    # The default icon theme is installed, not part of the source tree.
    postInstall = ''
      wrapProgram $out/bin/stilra-panel \
        --suffix XDG_DATA_DIRS : ${pkgs.papirus-icon-theme}/share:${panelFonts} \
        --prefix PATH : ${pkgs.lib.makeBinPath appImageReaders}
    '';
  };

  # Authenticate and check account status through the host's stilra-lock PAM service.
  lock = component {
    pname = "stilra-lock";
    crates = [ "stilra-lock" ];
    compile.STILRA_PAMTESTER = pkgs.lib.getExe pkgs.pamtester;
  };

  # On-screen indicators and power menu.
  osd = component { pname = "stilra-osd"; crates = [ "stilra-osd" ]; };

  polkit = component {
    pname = "stilra-polkit";
    crates = [ "stilra-polkit" ];
    compile.STILRA_OPENVPN_AUTH_DIALOG = "${pkgs.networkmanager-openvpn}/libexec/nm-openvpn-auth-dialog";
  };

  greeter = component {
    pname = "stilra-greeter";
    crates = [ "stilra-greeter" ];
  };

  # Compress and Extract probe `archiver = bsdtar` on PATH, so the wrapper supplies it;
  # video thumbnails use ffmpegthumbnailer and network browsing reads local addresses with ip.
  filesRuntime = [ pkgs.coreutils pkgs.glibc.getent ] ++ appImageReaders ++ [
    pkgs.ffmpegthumbnailer pkgs.ffmpeg pkgs.glib pkgs.iproute2
  ];

  files-runtime = pkgs.symlinkJoin { name = "files-runtime"; paths = filesRuntime; };

  files = component {
    pname = "stilra-files";
    crates = [ "stilra-files" ];
    passthru.runtimeInputs = filesRuntime;
    postInstall = ''
      data=packages/stilra-files/main/data
      ${desktopEntry "$data" "files"}
      # Folders open in Files in Stilra sessions only; a user's mimeapps.list still wins.
      install -Dm644 "$data/wm-mimeapps.list" -t "$out/share/applications"
      install -Dm644 "$data/files.portal" -t "$out/share/xdg-desktop-portal/portals"
      service=org.freedesktop.impl.portal.desktop.files.service
      install -Dm644 "$data/$service" -t "$out/share/dbus-1/services"
      substituteInPlace "$out/share/dbus-1/services/$service" --replace-fail @bindir@ "$out/bin"
      wrapProgram "$out/bin/stilra-files" \
        --prefix PATH : ${pkgs.lib.makeBinPath filesRuntime} \
        --run 'export XDG_DATA_DIRS="''${XDG_DATA_DIRS:-/usr/local/share:/usr/share}:${pkgs.papirus-icon-theme}/share:${pkgs.shared-mime-info}/share:${pkgs.inter}/share:${pkgs.noto-fonts}/share"'
      # Typing `files` still opens the file manager.
      ln -s stilra-files "$out/bin/files"
      mkdir -p "$out/libexec"
      mv "$out/bin/stilra-files-remove" "$out/libexec/stilra-files-remove"
      policy="$out/share/polkit-1/actions/org.stilra.files.remove.policy"
      install -Dm644 "$data/org.stilra.files.remove.policy" "$policy"
      substituteInPlace "$policy" --replace-fail @helper@ "$out/libexec/stilra-files-remove"
    '';
    compile = {
      STILRA_ZIP_BSDTAR = "${pkgs.lib.getBin pkgs.libarchive}/bin/bsdtar";
      preBuild = ''
        export STILRA_FILES_REMOVE_HELPER="$out/libexec/stilra-files-remove"
      '';
    };
  };

  # Only the opt-in NixOS module installs the helper and its Polkit action.
  stilra-samba-admin = pkgs.lib.makeOverridable ({ samba ? pkgs.samba }:
    let bin = "${pkgs.lib.getBin samba}/bin";
    in component {
      pname = "stilra-samba-admin";
      crates = [ "stilra-samba-admin" ];
      postInstall = ''
        mkdir -p "$out/libexec"
        mv "$out/bin/stilra-samba-admin" "$out/libexec/stilra-samba-admin"
        policy="$out/share/polkit-1/actions/org.stilra.files.samba-admin.policy"
        install -Dm644 packages/stilra-files/samba-admin/data/org.stilra.files.samba-admin.policy "$policy"
        substituteInPlace "$policy" --replace-fail @helper@ "$out/libexec/stilra-samba-admin"
        for tool in testparm net smbcontrol smbpasswd pdbedit; do
          test -x "${bin}/$tool"
        done
      '';
      compile = {
        STILRA_TESTPARM = "${bin}/testparm";
        STILRA_NET = "${bin}/net";
        STILRA_SMBCONTROL = "${bin}/smbcontrol";
        STILRA_SMBPASSWD = "${bin}/smbpasswd";
        STILRA_PDBEDIT = "${bin}/pdbedit";
        STILRA_SYSTEMCTL = "${pkgs.systemd}/bin/systemctl";
        STILRA_GETENT = "${pkgs.getent}/bin/getent";
      };
    }
  ) {};

  # NixOS VM test helpers: journal waits, failure diagnostics, log guard and stress verification.
  stilra-vmtest = component { pname = "stilra-vmtest"; crates = [ "stilra-vmtest" ]; };

  # Root service and Samba connection check for the opt-in sharing module.
  stilra-share-guard = pkgs.lib.makeOverridable ({ samba ? pkgs.samba }:
    let bin = "${pkgs.lib.getBin samba}/bin";
    in component {
      pname = "stilra-share-guard";
      crates = [ "stilra-share-guard" ];
      compile = {
        STILRA_PDBEDIT = "${bin}/pdbedit";
        STILRA_SMBCONTROL = "${bin}/smbcontrol";
        STILRA_NFT = "${pkgs.nftables}/bin/nft";
        STILRA_IPSET = "${pkgs.ipset}/bin/ipset";
        STILRA_IP = "${pkgs.iproute2}/bin/ip";
        STILRA_JOURNALCTL = "${pkgs.systemd}/bin/journalctl";
        # Router key proofs for trusted networks: HTTPS, then SSH.
        STILRA_CURL = "${pkgs.curl}/bin/curl";
        STILRA_SSH = "${pkgs.openssh}/bin/ssh";
      };
    }
  ) {};

  # Offline ZeroTier member directory importer for the panel module; std only.
  stilra-zerotier-import = component {
    pname = "stilra-zerotier-import";
    crates = [ "stilra-zerotier-import" ];
  };

  screenshot = component { pname = "stilra-screenshot"; crates = [ "stilra-screenshot" ]; };

  image-viewer = component {
    pname = "stilra-image-viewer";
    crates = [ "stilra-image-viewer" ];
    # Keep the standalone picker independent of Files source and revision stamps.
    compile.STILRA_VIEWER_ZENITY = pkgs.lib.getExe pkgs.zenity;
    postInstall = ''
      ${desktopEntry "packages/stilra-image-viewer/main/data" "image-viewer"}
    '';
  };

  stilra-task-manager = component {
    pname = "stilra-task-manager";
    crates = [ "stilra-task-manager" ];
    postInstall = ''
      data=packages/stilra-task-manager/main/data
      ${desktopEntry "$data" "stilra-task-manager"}
      mkdir -p "$out/libexec"
      mv "$out/bin/stilra-priority" "$out/libexec/stilra-priority"
      policy="$out/share/polkit-1/actions/org.stilra.task-manager.policy"
      install -Dm644 "$data/org.stilra.task-manager.policy" "$policy"
      substituteInPlace "$policy" --replace-fail @helper@ "$out/libexec/stilra-priority"
    '';
    # The helper path is the component's own output; the stamp relocates it.
    compile.preBuild = ''
      export STILRA_PRIORITY_HELPER="$out/libexec/stilra-priority"
    '';
  };

  stilra-seek = component {
    pname = "stilra-seek";
    crates = [ "stilra-seek" ];
    postInstall = ''
      wrapProgram "$out/bin/stilra-seek" \
        --prefix PATH : ${pkgs.lib.makeBinPath appImageReaders} \
        --suffix PATH : ${pkgs.lib.makeBinPath [ pkgs.glib pkgs.wl-clipboard ]} \
        --run 'export XDG_DATA_DIRS="''${XDG_DATA_DIRS:-/usr/local/share:/usr/share}:${pkgs.shared-mime-info}/share:${pkgs.papirus-icon-theme}/share"'
    '';
  };

  stilra-profile = component {
    pname = "stilra-profile";
    crates = [ "stilra-profile" ];
    # Session recordings are zstd frames.
    compile.STILRA_ZSTD_LIBRARY = zstdLibrary;
    # perf records and binutils symbolizes; nothing else, no scripting runtime.
    postInstall = ''
      wrapProgram $out/bin/stilra-profile \
        --suffix PATH : ${pkgs.lib.makeBinPath [ pkgs.binutils pkgs.linuxPackages.perf ]}
    '';
  };

  notifications = component {
    pname = "stilra-notifications";
    crates = [ "stilra-notifications-daemon" ];
    postInstall = ''
      wrapProgram $out/bin/stilra-notify \
        --prefix PATH : ${pkgs.lib.makeBinPath [ pkgs.dbus pkgs.pulseaudio ]} \
        --suffix XDG_DATA_DIRS : ${pkgs.sound-theme-freedesktop}/share:${panelFonts}
    '';
  };

  components = { inherit wm panel notifications lock osd files greeter polkit screenshot image-viewer stilra-task-manager stilra-profile; };
  desktop = pkgs.lib.makeOverridable ({ enableSeek ? true }: pkgs.symlinkJoin {
    name = "desktop-${version}";
    paths = builtins.attrValues components ++ pkgs.lib.optional enableSeek stilra-seek;
    meta = { inherit license; };
  }) {};
in {
  inherit rust libraries buildInputs appImageReaders;
  packages = components // {
    inherit compositor wallpaper portal desktop sunity-cursors stilra-seek files-runtime stilra-samba-admin stilra-share-guard stilra-zerotier-import stilra-vmtest;
  };
}
