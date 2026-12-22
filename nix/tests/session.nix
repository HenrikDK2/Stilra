{ pkgs, packages, module }:
let
  vmtest = "${packages.stilra-vmtest}/bin/stilra-vmtest";
  alternate = pkgs.writeTextFile {
    name = "weston-test-session";
    destination = "/share/wayland-sessions/test-weston.desktop";
    passthru.providedSessions = [ "test-weston" ];
    text = ''
      [Desktop Entry]
      Name=Weston
      Exec=${pkgs.systemd}/bin/systemd-cat --identifier=test-weston ${pkgs.weston}/bin/weston --backend=headless --socket=test-weston
      DesktopNames=Weston
      Type=Application
    '';
  };
  loggedSession = pkgs.writeTextFile {
    name = "stilra-test-session";
    destination = "/share/wayland-sessions/stilra.desktop";
    passthru.providedSessions = [ "stilra" ];
    text = ''
      [Desktop Entry]
      Name=Stilra
      Exec=${pkgs.systemd}/bin/systemd-cat --identifier=stilra-session ${pkgs.coreutils}/bin/env WAYLAND_DEBUG=server ${packages.compositor}/bin/stilra-session
      DesktopNames=wm
      Type=Application
    '';
  };
  # A second folder handler, searched before the system's: GIO picks it without a default.
  folderRival = pkgs.symlinkJoin {
    name = "folder-rival";
    paths = [
      (pkgs.writeTextDir "applications/folder-rival.desktop" ''
        [Desktop Entry]
        Type=Application
        Name=Folder Rival
        Exec=${pkgs.coreutils}/bin/true %F
        MimeType=inode/directory;
      '')
      (pkgs.writeTextDir "applications/mimeinfo.cache" ''
        [MIME Cache]
        inode/directory=folder-rival.desktop;
      '')
    ];
  };
  authorize = pkgs.writeShellScriptBin "journey-authorize" ''
    status=0
    /run/wrappers/bin/pkexec ${pkgs.coreutils}/bin/touch /run/journey-authorized || status=$?
    echo "$status" | ${pkgs.systemd}/bin/systemd-cat --identifier=journey-pkexec
  '';
  vpnSecret = pkgs.writeShellScript "journey-vpn-keyring" ''
    set -eu
    tool=${pkgs.libsecret}/bin/secret-tool
    set -- "$1" connection-uuid 1321ede4-d3a6-42b9-b7f2-6185d4360ee7 setting-name vpn setting-key password
    case "$1" in
      store)
        shift
        printf %s 'guest-vpn-fixture' | "$tool" store --label="Guest VPN" "$@"
        ;;
      lookup)
        test "$("$tool" "$@")" = 'guest-vpn-fixture'
        ;;
    esac
  '';
in pkgs.testers.nixosTest {
  name = "stilra-session";
  nodes.machine = { config, lib, ... }: {
    imports = [ module ];
    nixpkgs.overlays = [ (_: _: { stilraPackages = packages; }) ];
    services.stilra.greeter = { enable = true; users = [ "alice" ]; };
    services.displayManager.sessionPackages = lib.mkForce [ loggedSession alternate ];
    users.users.alice = {
      isNormalUser = true;
      uid = 1000;
      password = "test";
      linger = true;
      extraGroups = [ "wheel" ];
      shell = pkgs.fish;
    };
    environment.systemPackages = [ pkgs.foot authorize ];
    fonts.packages = [ pkgs.noto-fonts ];
    programs.stilra.settings.terminal = "foot";
    programs.fish.enable = true;
    programs.stilra.installDefaults = true;
    programs.stilra.settings.output.scale = 1.15;
    hardware.graphics.enable = true;
    documentation.man.enable = false;
    # Headless frame recordings use tmpfs, including 5120x1440 PPMs.
    virtualisation = { memorySize = 6144; cores = 2; qemu.options = [ "-vga virtio" "-device virtio-keyboard-pci" "-device virtio-mouse-pci" ]; };
    # Bind the display only after the greeter starts so the driver generates real DRM events.
    boot.blacklistedKernelModules = [ "virtio_gpu" ];
    # Under TCG, greetd can reach logind before udev has assigned the guest devices to the seat.
    systemd.services.greetd = {
      after = [ "systemd-udev-trigger.service" ];
      preStart = ''
        ${config.systemd.package}/bin/udevadm settle --timeout=90
      '';
    };
    systemd.services.journey-logs = {
      requiredBy = [ "greetd.service" ];
      before = [ "greetd.service" ];
      unitConfig.RequiresMountsFor = "/tmp/shared";
      serviceConfig.ExecStart = ''
        ${pkgs.coreutils}/bin/stdbuf -oL ${pkgs.systemd}/bin/journalctl --boot --follow --lines=all --output=cat "--grep=level=(Warn|Error) component=" SYSLOG_IDENTIFIER=stilra-greeter SYSLOG_IDENTIFIER=stilra-session
      '';
      serviceConfig.StandardOutput = "append:/tmp/shared/guest/session.log";
    };
  };

  testScript = ''
    import json
    import os
    import queue
    import re
    import shlex
    import signal
    import subprocess
    import threading
    from datetime import timedelta

    class LogGuard:
        """Interrupt a blocked interaction when a private desktop log reports a problem.

        The scanning runs in `stilra-vmtest log-guard`; a failure it reports interrupts the
        driver with SIGUSR1, and `begin` and the end of the `with` block report their own.
        """

        def __init__(self, *directories):
            self.directories = directories
            self.replies = queue.Queue()
            self.failure = None

        def __enter__(self):
            self.process = subprocess.Popen(
                ["${vmtest}", "log-guard", *map(str, self.directories)],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
            )
            self.previous = signal.signal(signal.SIGUSR1, self.interrupt)
            threading.Thread(target=self.read, daemon=True).start()
            return self

        def interrupt(self, *_):
            raise RuntimeError(self.failure)

        def read(self):
            assert self.process.stdout is not None
            for line in self.process.stdout:
                kind, _, text = line.rstrip("\n").partition(" ")
                if kind == "fail":
                    self.failure = text
                    os.kill(os.getpid(), signal.SIGUSR1)
                else:
                    self.replies.put((kind, text))
            self.replies.put(("eof", "log guard exited"))

        def request(self, line):
            assert self.process.stdin is not None
            self.process.stdin.write(line + "\n")
            self.process.stdin.flush()
            kind, text = self.replies.get()
            if kind != "ok":
                raise RuntimeError(text)

        def begin(self, name, rules=()):
            """Rules are (category, full message regex, reason or bug reference[, "Error"]).

            Rules excuse warnings; an error is excused only when its rule names "Error".
            """
            self.request("begin " + json.dumps({"name": name, "rules": [list(rule) for rule in rules]}))

        def __exit__(self, *exc):
            try:
                self.request("stop " + ("clean" if exc[0] is None else "abort"))
            finally:
                assert self.process.stdin is not None
                self.process.stdin.close()
                self.process.wait()
                signal.signal(signal.SIGUSR1, self.previous)

    def event(pattern, *filters):
        if not any("=" in item and not item.startswith("--") for item in filters):
            filters += ("SYSLOG_IDENTIFIER=stilra-session",)

        status, output = machine.execute(
            "${vmtest} wait-event " + shlex.join((pattern, *filters)),
            timeout=timedelta(minutes=3),
        )
        assert status == 0, f"missing journal event {pattern}:\n{output}"

    def after_now():
        cursor = machine.succeed("journalctl -n1 --show-cursor -o cat | sed -n 's/^-- cursor: //p'").strip()
        assert cursor
        return "--after-cursor=" + cursor

    def greeter(*filters):
        event(r"^drawn$", "SYSLOG_IDENTIFIER=stilra-greeter", *filters)

    def weston_ready(*filters):
        event(r"launching '.*/weston-desktop-shell'$", "SYSLOG_IDENTIFIER=test-weston", *filters)

    manager = "systemctl --user --machine=alice@.host"
    run = "systemd-run --user --machine=alice@.host --pipe --wait --quiet "

    def manager_environment():
        return dict(line.split("=", 1) for line in
                    machine.succeed(manager + " show-environment").splitlines())

    def vpn_keyring(command):
        machine.succeed(run + "${pkgs.glib.bin}/bin/gdbus call --session "
                        "--dest org.freedesktop.secrets --object-path /org/freedesktop/secrets "
                        "--method org.freedesktop.Secret.Service.ReadAlias default "
                        "| grep -Fq /org/freedesktop/secrets/collection/login")
        machine.succeed(run + "${pkgs.glib.bin}/bin/gdbus call --session "
                        "--dest org.freedesktop.secrets --object-path /org/freedesktop/secrets/collection/login "
                        "--method org.freedesktop.DBus.Properties.Get org.freedesktop.Secret.Collection Locked "
                        "| grep -Fq false")
        machine.succeed(run + "${vpnSecret} " + command, timeout=timedelta(seconds=30))

    kms_lavapipe = (
        "renderer",
        r"GPU Vulkan initialization failed: no matching Vulkan 1\.2 device with dma-buf and external semaphore fd support for dev_t \d+; composing on lavapipe",
        "The guest's virtio display has no GPU Vulkan device; the compositor draws on lavapipe",
    )
    virtio_scanout = (
        "kms",
        re.escape("kms: GPU scanout targets unavailable (No such device (os error 19)); dumb buffers"),
        "The 2D virtio device cannot import lavapipe scanout images and uses DRM dumb buffers",
    )
    lavapipe_notice = (
        "config",
        r"No graphics card is available, so the screen is drawn by the processor\. Animations and video may be slow\.",
        "The once-per-session lavapipe notice of a GPU-less display",
    )
    guest_frame_budget = (
        "frame",
        "compose time exceeded refresh budget",
        "The emulated KMS display has a real refresh budget even under QEMU TCG",
    )
    accelerated = os.access("/dev/kvm", os.R_OK | os.W_OK)
    skipped = [
        "greeter display and soft reboot", "wrong and correct password login",
        "VPN keyring", "session environment", "virtio pointer and keyboard", "Files terminal scope",
        "pkexec cancel and authenticate", "lock and unlock", "logout to Weston",
        "alternate-session rejection", "keyring unlock after reboot",
    ]
    kms_rules = [kms_lavapipe, virtio_scanout, lavapipe_notice, guest_frame_budget]
    logs = machine.shared_dir / "guest"
    guard = LogGuard(logs)
    with guard:
        guard.begin("display arrives at the greeter", kms_rules)
        machine.start()
        with subtest("display arrives at the greeter"):
            event(r"category=kms msg=waiting for a connected DRM output", "SYSLOG_IDENTIFIER=stilra-greeter")
            machine.succeed("test ! -e /dev/dri/card0")
            compositor = r"pgrep -u greeter -x '(stilra-wm|\.stilra-wm-wrap)'"
            pid = machine.succeed(compositor).strip()
            # Non-dumpable: the kernel gives the files under /proc/<pid> (not the directory) to
            # root, so the greeter user cannot ptrace or read the process: no keystroke leaks.
            machine.succeed(f"test \"$(stat -c %U /proc/{pid}/environ)\" = root")
            machine.fail(f"runuser -u greeter -- cat /proc/{pid}/environ")
            cache = "/var/lib/stilra-greeter/cache"
            machine.succeed(f"grep -qzFx 'XDG_CACHE_HOME={cache}' /proc/{pid}/environ")
            machine.succeed(f"runuser -u greeter -- test -w {cache}")
            # The greeter enables the display keeper and its console exclusion by default.
            machine.wait_for_unit("stilra-display-keeper.service")
            machine.succeed("grep -qw 'fbcon=vc:2-63' /proc/cmdline")
            # Every account may publish its wallpaper frame; only the greeter reads the store.
            machine.wait_for_unit("stilra-greeter-backdrop.service")
            machine.succeed("test \"$(stat -c '%a %U' /run/stilra-greeter-backdrop/socket)\" = '666 greeter'")
            machine.succeed("test \"$(stat -c '%a %U' /var/lib/stilra-greeter/backdrops)\" = '700 greeter'")
            if not accelerated:
                # Software-emulated CPU (TCG): booting takes ~90 s and the compositor's 10 s
                # first-present watchdog cannot be met, so the proof ends at the boot proof.
                guard.begin("reduced run end", kms_rules)
                print("vm-test REDUCED (no /dev/kvm): only the boot proof ran (greeter starts as "
                      "the greeter user and waits for a DRM output). NOT run: " + ", ".join(skipped))
                raise SystemExit(0)
            machine.succeed("${pkgs.kmod}/bin/modprobe virtio_gpu")
            for category, pattern, _ in (kms_lavapipe, virtio_scanout):
                event(f"category={category} msg={pattern}$", "SYSLOG_IDENTIFIER=stilra-greeter")
            greeter()
            assert machine.succeed(compositor).strip() == pid
        guard.begin("soft reboot at the greeter", kms_rules)
        with subtest("soft reboot at the greeter"):
            boot = machine.succeed("cat /proc/sys/kernel/random/boot_id")
            invocation = machine.succeed("systemctl show -p InvocationID --value greetd.service")
            after = after_now()
            machine.execute("systemctl soft-reboot", check_return=False, check_output=False)
            # The virtio console stays connected while its guest shell restarts.
            machine.connected = False
            machine.connect()
            greeter(after)
            assert machine.succeed("cat /proc/sys/kernel/random/boot_id") == boot
            assert machine.succeed("systemctl show -p InvocationID --value greetd.service") != invocation
        guard.begin("greeter crash recovery", [
            *kms_rules,
            ("fatal", r"stilra-greeter exited with signal: 11 \(SIGSEGV\)",
             "the test sends the greeter SIGSEGV deliberately", "Error"),
        ])
        with subtest("a crashed greeter returns to the login screen"):
            invocation = machine.succeed("systemctl show -p InvocationID --value greetd.service")
            after = after_now()
            machine.succeed("pkill -SEGV -u greeter -x stilra-greeter")
            # nixpkgs restarts greetd only on a clean exit; the module forces Restart=always.
            greeter(after)
            machine.wait_for_unit("greetd.service")
            assert machine.succeed("systemctl show -p InvocationID --value greetd.service") != invocation
        with subtest("authenticate at the greeter"):
            event(r"^Started User Manager for UID 1000\.$", "UNIT=user@1000.service")
            baseline = manager_environment()
            guard.begin("reject wrong password", [
                *kms_rules,
                ("auth", "greetd reply", "PAM rejects the deliberately wrong password")
            ])
            machine.send_chars("wrong\n")
            event(r"category=auth .*denied=true .*msg=greetd reply", "SYSLOG_IDENTIFIER=stilra-greeter")
            relay = subprocess.run(["${vmtest}", "wait-text", str(logs / "session.log"), "denied=true msg=greetd reply\n"])
            assert relay.returncode == 0, "log relay missed PAM rejection"
            guard.begin("accept correct password", kms_rules)
            machine.send_chars("test\n")
            event(r"category=session msg=greetd accepted session start", "SYSLOG_IDENTIFIER=stilra-greeter")
        guard.begin("inspect session environment", kms_rules)
        machine.succeed(run + "${pkgs.glib.bin}/bin/gdbus wait --session org.freedesktop.impl.portal.desktop.wm",
                        timeout=timedelta(minutes=2))
        event(r"^Reached target Current graphical user session\.$", "_UID=1000")
        machine.succeed(manager + " is-active --quiet graphical-session.target")
        with subtest("folders open in Files"):
            folders = (run + "${pkgs.coreutils}/bin/env XDG_DATA_HOME=${folderRival} "
                       "{} ${pkgs.glib.bin}/bin/gio mime inode/directory")
            # The list applies to the Stilra session only; elsewhere the rival wins.
            other = machine.succeed(folders.format("XDG_CURRENT_DESKTOP=Weston"))
            assert "folder-rival.desktop" in other.splitlines()[0], other
            stilra = machine.succeed(folders.format(""))
            assert "files.desktop" in stilra.splitlines()[0], stilra
        with subtest("the desktop wallpaper reaches the login screen"):
            frames = "/var/lib/stilra-greeter/backdrops/1000"
            machine.wait_until_succeeds(f"test -n \"$(ls -A {frames})\"", timeout=timedelta(minutes=1))
            machine.succeed(f"test \"$(stat -c '%a %U' {frames})\" = '700 greeter'")
            machine.fail("runuser -u alice -- ls /var/lib/stilra-greeter/backdrops")
        with subtest("store a VPN password in the PAM login keyring"):
            vpn_keyring("store")
            vpn_keyring("lookup")
        machine.succeed(run + "${pkgs.glib.bin}/bin/gdbus call --session "
                        "--dest org.freedesktop.portal.Desktop --object-path /org/freedesktop/portal/desktop "
                        "--method org.freedesktop.DBus.Properties.Get org.freedesktop.portal.ScreenCast version",
                        timeout=timedelta(minutes=2))
        machine.succeed(run + "${pkgs.runtimeShell} -ec " + shlex.quote("""
          test "$SHELL" = "$(getent passwd alice | cut -d: -f7)"
          test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
          test "$XCURSOR_THEME" = Sunity-cursors
          test "$XCURSOR_SIZE" = 24
          test -n "$XCURSOR_PATH"
          wsdd --no-host --discovery --version
          test -z "$GTK_THEME"
          IFS=:
          for theme in Adwaita Papirus-Dark hicolor; do
            found=
            for dir in $XDG_DATA_DIRS; do
              if test -r "$dir/icons/$theme/index.theme"; then found=yes; break; fi
            done
            test "$found" = yes
          done
        """))
        for process in ("stilra-wm", "stilra-panel", "stilra-portal"):
            # comm is cut to 15 bytes, which shortens the nix wrapper names.
            wrapped = f".{process}-wrapped"[:15]
            machine.succeed(f"pgrep -u alice -x '({process}|\\{wrapped})'")

        with subtest("session compositor holds CAP_SYS_NICE only until before its clients"):
            # Log fields are Debug-formatted: strings appear quoted.
            event(r'category=startup .*binary="/run/wrappers/bin/stilra-wm" variant="wrapper" msg=starting compositor')
            event(r'category=privilege .*cap_prm="0x800000" .*cap_amb="0x800000" no_new_privs=false msg=capabilities at start')
            event(r'category=privilege state="dropped" .*msg=CAP_SYS_NICE dropped')
            # Decision: the bounding set stays unchanged (the wrapper grants no CAP_SETPCAP).
            event(r'category=privilege state="dropped" .*bounding="unchanged" msg=CAP_SYS_NICE dropped')
            event(r'category=privilege .*cap_prm="0x0" cap_eff="0x0" cap_inh="0x0" cap_amb="0x0" cap_bnd="0x[0-9a-f]+" msg=capabilities after drop')
            event(r'category=renderer .*global_priority="\w+" .*msg=Vulkan device selected')
            machine.succeed("${pkgs.runtimeShell} -ec " + shlex.quote("""
              cap() { sed -n "s/^$1:\\t//p" "$2"; }
              wm=$(pgrep -u alice -x '(stilra-wm|\\.stilra-wm-wrap)')
              for status in /proc/"$wm"/task/*/status; do
                for set in CapPrm CapEff CapInh CapAmb; do
                  test $(( 0x$(cap "$set" "$status") & 0x800000 )) -eq 0
                done
              done
              grep -q '^NoNewPrivs:[[:space:]]0$' /proc/"$wm"/status
              panel=$(pgrep -u alice -x '(stilra-panel|\\.stilra-panel-w)')
              for set in CapPrm CapEff CapInh CapAmb; do
                test "$(cap "$set" /proc/"$panel"/status)" = 0000000000000000
              done
              # Bounding set unchanged: still holds CAP_SYS_NICE, as any user process's does.
              for status in /proc/"$wm"/task/*/status; do
                test $(( 0x$(cap CapBnd "$status") & 0x800000 )) -ne 0
                test "$(cap CapBnd "$status")" = "$(cap CapBnd /proc/"$panel"/status)"
              done
            """))

        with subtest("only root and the users group may run the capability wrapper"):
            machine.succeed("stat -c '%U:%G %A' /run/wrappers/bin/stilra-wm | grep -qx 'root:users -r-x--x---'")
            machine.succeed("runuser -u alice -- test -x /run/wrappers/bin/stilra-wm")
            machine.fail("runuser -u greeter -- test -x /run/wrappers/bin/stilra-wm")

        with subtest("a loader override drops CAP_SYS_NICE before the device opens"):
            machine.succeed("${pkgs.runtimeShell} -ec " + shlex.quote("""
              runtime=$(mktemp -d)
              chown alice "$runtime"
              chmod 700 "$runtime"
              printf '%s' '{"file_format_version":"1.0.0","ICD":{"library_path":"/tmp/bogus/libvulkan_bogus.so","api_version":"1.3.0"}}' \\
                > /tmp/bogus_icd.json
              chmod 644 /tmp/bogus_icd.json
              runuser -u alice -- env -i HOME=/home/alice XDG_RUNTIME_DIR="$runtime" \\
                VK_DRIVER_FILES=/tmp/bogus_icd.json ${pkgs.coreutils}/bin/timeout 20 \\
                /run/wrappers/bin/stilra-wm --backend headless --socket wm-env-test > /tmp/wm-env.log 2>&1 || true
            """))
            lines = machine.succeed("cat /tmp/wm-env.log").splitlines()

            def first(pattern):
                found = [i for i, line in enumerate(lines) if re.search(pattern, line)]
                return found[0] if found else None

            # The wrapper did grant it; startup dropped it before any Vulkan device existed.
            granted = first(r'category=privilege .*cap_prm="0x800000" .*msg=capabilities at start')
            dropped = first(r'category=privilege state="dropped" reason="environment" '
                            r'variable="VK_DRIVER_FILES" msg=dropped: environment')
            clean = first(r'category=privilege .*cap_prm="0x0" cap_eff="0x0" cap_inh="0x0" cap_amb="0x0" .*msg=capabilities after drop')
            device = first(r'Vulkan device selected|early Vulkan open')
            assert None not in (granted, dropped, clean), "\n".join(lines)
            assert device is None or dropped < device, "\n".join(lines)
            assert first(r'global_priority="granted"') is None, "\n".join(lines)

        with subtest("user loader files and Mesa user paths are never opened while CAP_SYS_NICE is held"):
            machine.succeed("${pkgs.runtimeShell} -ec " + shlex.quote("""
              home=/tmp/wm-home
              mkdir -p "$home/.local/share/vulkan/icd.d" "$home/.config/vulkan/loader_settings.d" "$home/.cache"
              printf '%s' '{"file_format_version":"1.0.0","ICD":{"library_path":"/tmp/evil/libvulkan_evil.so","api_version":"1.3.0"}}' \\
                > "$home/.local/share/vulkan/icd.d/evil.json"
              printf '%s' '{"file_format_version":"1.0.0","settings":{"layers":[{"control":"on","name":"VK_LAYER_evil","path":"/tmp/evil/layer.json","treat_as_implicit_manifest":true}]}}' \\
                > "$home/.config/vulkan/loader_settings.d/vk_loader_settings.json"
              printf '%s' '<driconf><device><application name="all"><option name="evil" value="1"/></application></device></driconf>' \\
                > "$home/.drirc"
              chown -R alice "$home"
              # Planted in the watched real home too, so an open there is seen and fails the subtest.
              mkdir -p /home/alice/.cache/mesa_shader_cache
              printf '%s' '<driconf/>' > /home/alice/.drirc
              chown -R alice /home/alice/.drirc /home/alice/.cache
            """))
            machine.succeed("systemd-run --unit=wm-home-watch ${pkgs.inotify-tools}/bin/inotifywait -m -r "
                            "-e open,create --format '%w%f %e' -o /tmp/wm-home.events /tmp/wm-home /home/alice")
            machine.wait_until_succeeds("journalctl -u wm-home-watch | grep -q 'Watches established'")
            machine.succeed("${pkgs.runtimeShell} -ec " + shlex.quote("""
              home=/tmp/wm-home
              runtime=$(mktemp -d)
              chown alice "$runtime"
              chmod 700 "$runtime"
              runuser -u alice -- env -i HOME="$home" XDG_RUNTIME_DIR="$runtime" \\
                XDG_DATA_HOME="$home/.local/share" XDG_CONFIG_HOME="$home/.config" XDG_CACHE_HOME="$home/.cache" \\
                ${pkgs.coreutils}/bin/timeout 20 \\
                /run/wrappers/bin/stilra-wm --backend headless --socket wm-user-test > /tmp/wm-user.log 2>&1 || true
            """))
            # The watcher must see a read of the planted files, or the check below proves nothing.
            machine.succeed("runuser -u alice -- cat /tmp/wm-home/.drirc > /dev/null")
            machine.wait_until_succeeds(r"grep -q '\.drirc OPEN' /tmp/wm-home.events")
            machine.succeed("systemctl stop wm-home-watch")
            lines = machine.succeed("cat /tmp/wm-user.log").splitlines()
            events = machine.succeed("cat /tmp/wm-home.events").splitlines()
            evidence = "\n".join(lines + events)

            def first(pattern):
                found = [i for i, line in enumerate(lines) if re.search(pattern, line)]
                return found[0] if found else None

            granted = first(r'category=privilege .*cap_prm="0x800000" .*msg=capabilities at start')
            early = first(r'category=renderer .*loader="icd" .*msg=early Vulkan open')
            dropped = first(r'category=privilege state="dropped" .*msg=CAP_SYS_NICE dropped')
            assert None not in (granted, early, dropped) and granted < early < dropped, evidence
            # The renderer reuses the early device, so no loader runs in this process at all:
            # any open of these paths before the manual read above was the compositor's.
            assert first(r'loader="icd" .*msg=Vulkan device selected') is not None, evidence
            manual = next(i for i, e in enumerate(events) if re.search(r'^/tmp/wm-home/\.drirc OPEN', e))
            # HOME is unset during the privileged open, so Mesa may fall back to the passwd home
            # (/home/alice/.cache/mesa_shader_cache, /home/alice/.drirc): watched too.
            planted = [e for e in events[:manual] if re.search(r'/vulkan|\.drirc|mesa_shader_cache', e)]
            assert not planted, evidence

        with subtest("greeter compositor, started without the wrapper, opens the default queue"):
            greeter_log = "SYSLOG_IDENTIFIER=stilra-greeter"
            event(r'category=privilege .*cap_prm="0x0" .*cap_amb="0x0" .*msg=capabilities at start', greeter_log)
            event(r'category=privilege state="missing" msg=CAP_SYS_NICE missing', greeter_log)
            event(r'category=renderer .*global_priority="(missing|unsupported)" .*msg=Vulkan device selected',
                  greeter_log)

        machine.succeed("systemd-run --user --machine=alice@.host --unit=files-test "
                        "--setenv=WAYLAND_DEBUG=client ${packages.files}/bin/stilra-files")
        event(r'xdg_toplevel[@#]\d+\.set_app_id.*"files"', "_SYSTEMD_USER_UNIT=files-test.service")
        event(r"wl_keyboard[@#]\d+\.enter", "_SYSTEMD_USER_UNIT=files-test.service")
        machine.succeed(run + "${pkgs.runtimeShell} -ec " + shlex.quote("""
          pid=$(systemctl --user show files-test.service --property=MainPID --value)
          test "$pid" -gt 0
          dirs=$(tr '\\0' '\\n' </proc/"$pid"/environ | sed -n 's/^XDG_DATA_DIRS=//p')
          IFS=:
          for dir in $dirs; do
            if test -r "$dir/icons/Papirus/48x48/places/folder.svg"; then exit 0; fi
          done
          exit 1
        """))
        with subtest("virtio pointer and keyboard"):
            guard.begin("click Files using virtio input", kms_rules)
            mice = machine.send_monitor_command("info mice")
            mouse = re.search(r"Mouse #(\d+): QEMU Virtio Mouse", mice)
            assert mouse, mice
            machine.send_monitor_command(f"mouse_set {mouse[1]}")
            machine.send_monitor_command("mouse_move -4096 -4096")
            # Click the file pane so sidebar actions cannot open a dialog.
            machine.send_monitor_command("mouse_move 640 360")
            machine.send_monitor_command("mouse_button 1")
            machine.send_monitor_command("mouse_button 0")
            event(r"wl_pointer[@#]\d+\.button", "_SYSTEMD_USER_UNIT=files-test.service")
            after = after_now()
            machine.send_key("shift")
            event(r"wl_keyboard[@#]\d+\.key, \(\d+, \d+, 42, 1\)",
                  "_SYSTEMD_USER_UNIT=files-test.service", after)
        with subtest("keep a Files terminal after stopping its launcher service"):
            guard.begin("launch a terminal from Files", kms_rules)
            after = after_now()
            machine.send_key("ctrl-alt-t")
            event(r'app_id=Some\("foot"\).*msg=first map', after)
            foot_pid = machine.succeed("pgrep -u alice -x foot").strip()
            assert foot_pid.isdecimal(), foot_pid
            machine.succeed(manager + " stop files-test.service")
            machine.succeed("kill -0 " + foot_pid)
            foot_scope = machine.succeed(
                manager + " list-units --plain --no-legend 'app-wm-foot-*.scope' | awk '{print $1}'"
            ).strip()
            assert re.fullmatch(r"app-wm-foot-[0-9a-f]{16}\.scope", foot_scope), foot_scope
            machine.succeed(manager + " is-active --quiet " + foot_scope)
        with subtest("cancel and authenticate pkexec"):
            guard.begin("cancel and authenticate pkexec", kms_rules)
            machine.succeed("test -u /run/wrappers/bin/pkexec")
            machine.succeed("test -u /run/wrappers/bin/polkit-agent-helper-1")
            after = after_now()
            machine.send_key("meta_l-ret")
            event(r'app_id=Some\("foot"\).*msg=first map', after)
            for cancel, status in ((True, 126), (False, 0)):
                after = after_now()
                machine.send_chars("journey-authorize\n")
                event(r'namespace="stilra-polkit".*msg=first map', after)
                event(r"component=stilra-polkit category=auth msg=authentication prompt ready$", after)
                if cancel:
                    machine.send_key("esc")
                else:
                    machine.send_chars("test\n")

                event(f"^{status}$", "SYSLOG_IDENTIFIER=journey-pkexec", after)
                if cancel:
                    machine.fail("test -e /run/journey-authorized")
                else:
                    machine.succeed("test -e /run/journey-authorized")
        with subtest("lock and unlock session"):
            guard.begin("lock and unlock session", kms_rules)
            after = after_now()
            machine.send_key("meta_l-l")
            event(r"ext_session_lock_v1[@#]\d+\.locked", after)
            event(r"ext_session_lock_surface_v1[@#]\d+\.ack_configure", after)
            machine.send_chars("test\n")
            event(r"ext_session_lock_v1[@#]\d+\.unlock_and_destroy", after)
        with subtest("start Weston after logout"):
            guard.begin("log out and select Weston", kms_rules)
            after = after_now()
            machine.send_key("meta_l-shift-e")
            greeter(after)
            remaining = manager_environment()
            machine.fail(manager + " is-active --quiet stilra-session.target")
            machine.fail(manager + " is-active --quiet graphical-session.target")
            machine.fail(manager + " is-active --quiet " + foot_scope)
            changed = {name: (baseline.get(name), remaining.get(name))
                       for name in sorted(baseline.keys() | remaining.keys())
                       if baseline.get(name) != remaining.get(name)}
            assert not changed, f"user manager environment changed after logout: {changed}"
            for key in ("tab", "tab", "tab", "ret", "down", "ret"):
                machine.send_key(key)
            machine.send_chars("test\n")
            weston_ready(after)
            machine.succeed("test -S /run/user/1000/test-weston")
            machine.succeed("pgrep -u alice -x weston")
        with subtest("reject Stilra activation in the alternate session"):
            name = "org.freedesktop.impl.portal.desktop.wm"
            bus = (
                run + "${pkgs.dbus}/bin/dbus-send --session --print-reply "
                "--dest=org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus."
            )
            diagnostics = (
                "find /home/alice/.local/state/stilra/logs -type f "
                "-printf '%P %s %T@\n' | sort"
            )
            before = machine.succeed(diagnostics)
            activatable = machine.succeed(bus + "ListActivatableNames")
            assert '"org.freedesktop.FileManager1"' not in activatable, activatable
            machine.fail(bus + f"StartServiceByName string:{name} uint32:0")
            assert "boolean false" in machine.succeed(bus + f"NameHasOwner string:{name}")
            assert machine.succeed(diagnostics) == before
        with subtest("unlock the VPN login keyring after reboot"):
            guard.begin("unlock the VPN login keyring after reboot", kms_rules)
            boot = machine.succeed("cat /proc/sys/kernel/random/boot_id")
            machine.shutdown()
            machine.start()
            assert machine.succeed("cat /proc/sys/kernel/random/boot_id") != boot
            machine.succeed("${pkgs.kmod}/bin/modprobe virtio_gpu")
            greeter()
            machine.send_chars("test\n")
            weston_ready()
            vpn_keyring("lookup")
  '';
}
