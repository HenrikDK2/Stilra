{ pkgs, packages, module }:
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
      shell = pkgs.fish;
    };
    programs.fish.enable = true;
    programs.stilra.installDefaults = true;
    programs.stilra.settings.output.scale = 1.15;
    hardware.graphics.enable = true;
    virtualisation = { memorySize = 3072; cores = 2; qemu.options = [ "-vga virtio" ]; };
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

    machine.start()
    greeter()
    machine.send_chars("test\n")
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
    machine.succeed("pgrep -u alice -x weston")
  '';
}
