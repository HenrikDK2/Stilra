{ pkgs, packages, module, suite }:
let
  # Read past records and then follow new ones without a polling race.
  journalEvent = pkgs.writeScript "wait-journal-event" ''
    #!${pkgs.python3}/bin/python3
    import re
    import subprocess
    import sys

    pattern, *filters = sys.argv[1:]
    reader = subprocess.Popen(
        ["journalctl", "--boot", "--follow", "--lines=all", "--output=cat", *filters],
        stdout=subprocess.PIPE, text=True,
    )
    try:
        if not any(re.search(pattern, line) for line in reader.stdout):
            raise SystemExit("journal ended before " + pattern)
    finally:
        reader.terminate()
        reader.wait()
  '';
  alternate = pkgs.writeTextFile {
    name = "weston-test-session";
    destination = "/share/wayland-sessions/test-weston.desktop";
    passthru.providedSessions = [ "test-weston" ];
    text = ''
      [Desktop Entry]
      Name=Weston
      Exec=${pkgs.weston}/bin/weston --backend=headless-backend.so --socket=test-weston
      DesktopNames=Weston
      Type=Application
    '';
  };
in pkgs.testers.nixosTest {
  name = "stilra-session";
  nodes.machine = {
    imports = [ module ];
    nixpkgs.overlays = [ (_: _: { stilraPackages = packages; }) ];
    services.stilra.greeter = { enable = true; users = [ "alice" ]; };
    services.displayManager.sessionPackages = [ alternate ];
    users.users.alice = {
      isNormalUser = true;
      uid = 1000;
      password = "test";
      linger = true;
      extraGroups = [ "wheel" ];
      shell = pkgs.fish;
    };
    environment.systemPackages = [ pkgs.foot ];
    programs.stilra.settings.terminal = "foot";
    programs.fish.enable = true;
    programs.stilra.installDefaults = true;
    programs.stilra.settings.output.scale = 1.15;
    hardware.graphics.enable = true;
    virtualisation = { memorySize = 3072; cores = 2; qemu.options = [ "-vga virtio" "-device virtio-keyboard-pci" "-device virtio-mouse-pci" ]; };
    systemd.services.greetd.preStart = ''
      for spec in "greeter /var/lib/stilra-greeter/logs" "alice /home/alice/.local/state/stilra/logs"; do
        set -- $spec
        mkdir -p "$2"
        mount --bind "/tmp/shared/$1" "$2"
        chown -R "$1" "$2"
      done
    '';
    systemd.services.greetd.environment.WAYLAND_DEBUG = "client";
    systemd.paths.test-weston = {
      wantedBy = [ "multi-user.target" ];
      pathConfig.PathExists = "/run/user/1000/test-weston";
    };
    systemd.services.test-weston = {
      serviceConfig = { Type = "oneshot"; RemainAfterExit = true; };
      script = "echo alternate-session-ready";
    };
  };

  testScript = ''
    import shlex

    def event(pattern, *filters):
        machine.succeed(shlex.join(["${journalEvent}", pattern, *filters]), timeout=60)

    def greeter(*filters):
        event(r"wl_keyboard[@#]\d+\.enter", "SYSLOG_IDENTIFIER=stilra-greeter", *filters)

    import sys
    sys.path[:0] = ["${../../scripts/journey}", "${../../scripts/lib}"]
    from log_guard import LogGuard

    guard = LogGuard(machine.shared_dir / "greeter", machine.shared_dir / "alice")
    with guard:
        machine.start()
        guard.begin("authenticate at the greeter")
        with machine.subtest("authenticate at the greeter"):
            greeter()
            guard.begin("reject wrong password", [
                ("auth", "greetd reply", "PAM rejects the deliberately wrong password")
            ])
            machine.send_chars("wrong\n")
            event(r"category=auth .*denied=true .*msg=greetd reply", "SYSLOG_IDENTIFIER=stilra-greeter")
            guard.begin("accept correct password")
            machine.send_chars("test\n")
        guard.begin("inspect session environment")
        manager = "systemctl --user --machine=alice@.host"
        run = "systemd-run --user --machine=alice@.host --pipe --wait --quiet "
        machine.succeed(run + "${pkgs.glib.bin}/bin/gdbus wait --session org.freedesktop.impl.portal.desktop.wm",
                        timeout=60)
        machine.succeed(run + "sh -ec " + shlex.quote("""
          test "$SHELL" = "$(getent passwd alice | cut -d: -f7)"
          test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
          test "$XCURSOR_THEME" = Sunity-cursors
          test "$XCURSOR_SIZE" = 24
          test -n "$XCURSOR_PATH"
        """))
        for process in ("wm", "panel", "wm-portal"):
            machine.succeed(f"pgrep -u alice -x '({process}|\\.{process}-wrapped)'")

        machine.succeed("systemd-run --user --machine=alice@.host --unit=files-test "
                        "--setenv=WAYLAND_DEBUG=client files")
        event(r'xdg_toplevel[@#]\d+\.set_app_id.*"files"', "_SYSTEMD_USER_UNIT=files-test.service")
        event(r"wl_keyboard[@#]\d+\.enter", "_SYSTEMD_USER_UNIT=files-test.service")
        machine.succeed(run + "sh -ec " + shlex.quote("""
          dirs=$(tr '\\0' '\\n' </proc/$(pgrep -u alice -x files)/environ | sed -n 's/^XDG_DATA_DIRS=//p')
          IFS=:
          for dir in $dirs; do
            if test -r "$dir/icons/Papirus/48x48/places/folder.svg"; then exit 0; fi
          done
          exit 1
        """))
        with machine.subtest("virtio pointer and keyboard"):
            guard.begin("click Files using virtio input")
            machine.send_monitor_command("mouse_move 25 15")
            machine.send_monitor_command("mouse_button 1")
            machine.send_monitor_command("mouse_button 0")
            event(r"wl_pointer[@#]\d+\.button", "_SYSTEMD_USER_UNIT=files-test.service")
        with machine.subtest("cancel and authenticate pkexec"):
            guard.begin("cancel and authenticate pkexec")
            machine.send_key("meta_l-ret")
            event(r'app_id=Some\("foot"\).*msg=first map')
            for cancel in (True, False):
                cursor = machine.succeed("journalctl -n1 --show-cursor -o cat | sed -n 's/^-- cursor: //p'").strip()
                machine.send_chars("pkexec touch /run/journey-authorized\n")
                event(r'namespace="stilra-polkit".*msg=first map', "--after-cursor=" + cursor)
                if cancel:
                    machine.send_key("esc")
                    machine.fail("test -e /run/journey-authorized")
                else:
                    machine.send_chars("test\n")
                    event("journey-authorized", "SYSLOG_IDENTIFIER=pkexec", "--after-cursor=" + cursor)
                    machine.succeed("test -e /run/journey-authorized")
        with machine.subtest("lock and unlock session"):
            guard.begin("lock and unlock session")
            machine.send_key("meta_l-l")
            event(r"ext_session_lock_v1[@#]\d+\.locked")
            machine.send_chars("test\n")
            event(r"ext_session_lock_v1[@#]\d+\.unlock_and_destroy")
        guard.begin("log out and select Weston")
        imported = machine.succeed(manager + " show-environment")
        names = {line.partition("=")[0] for line in imported.splitlines()}
        names &= set("SHELL PATH XDG_RUNTIME_DIR XDG_DATA_HOME XDG_DATA_DIRS XDG_CONFIG_HOME XDG_CONFIG_DIRS WAYLAND_DISPLAY XDG_SESSION_TYPE XDG_CURRENT_DESKTOP XDG_SESSION_DESKTOP XCURSOR_THEME XCURSOR_SIZE XCURSOR_PATH NIXOS_OZONE_WL ELECTRON_OZONE_PLATFORM_HINT".split())
        cursor = machine.succeed("journalctl -n1 --show-cursor -o cat | sed -n 's/^-- cursor: //p'").strip()
        assert cursor
        machine.send_key("ctrl-alt-backspace")
        greeter("--after-cursor=" + cursor)
        remaining = machine.succeed(manager + " show-environment")
        machine.fail(manager + " is-active --quiet graphical-session.target")
        assert names.isdisjoint(line.partition("=")[0] for line in remaining.splitlines()), remaining
        for key in ("tab", "tab", "tab", "ret", "down", "ret"):
            machine.send_key(key)
        machine.send_chars("test\n")
        event("alternate-session-ready", "_SYSTEMD_UNIT=test-weston.service")
        machine.succeed("test -S /run/user/1000/test-weston")
        with machine.subtest("start Weston after logout"):
            machine.succeed("pgrep -u alice -x weston")
        with machine.subtest("shared desktop cases on software and Vulkan"):
            machine.succeed("runuser -u alice -- ${suite}", timeout=1800)
  '';
}
