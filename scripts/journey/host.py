"""Drive the real greeter and session on a private headless display."""

import json
import os
import pwd
import shlex
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time
from contextlib import ExitStack
from pathlib import Path

from desktop import Desktop, applications
from log_guard import LogGuard


def child(stack, argv, env):
    process = subprocess.Popen(argv, env=env, stdout=subprocess.PIPE)

    def stop():
        if process.poll() is None:
            process.terminate()
        process.wait(timeout=10)

    stack.callback(stop)
    return process


def environment(root, binaries, renderer):
    env = {
        key: os.environ[key]
        for key in ("PATH", "LD_LIBRARY_PATH", "FONTCONFIG_FILE", "XDG_DATA_DIRS", "VK_DRIVER_FILES")
        if key in os.environ
    }
    user = pwd.getpwuid(os.getuid()).pw_name
    shims = root / "bin"
    shims.mkdir()
    proof = shims / "journeyproof"
    proof.write_text(
        '#!/bin/sh\nprintenv SHELL XCURSOR_THEME > "$HOME/terminal-env"\n'
        'printf "\\033[42m    hi    \\033[0m\\n"\n'
    )
    proof.chmod(0o700)
    for name in ("systemctl", "dbus-update-activation-environment"):
        path = shims / name
        path.write_text(
            '#!/bin/sh\n'
            'test "$DBUS_SESSION_BUS_ADDRESS" = "unix:path=$HOME/bus" || exit 75\n'
            'printf "%s %s\\n" "${0##*/}" "$*" >> "$HOME/activation"\n'
        )
        path.chmod(0o700)

    env.update(
        HOME=str(root), USER=user, LOGNAME=user, SHELL=pwd.getpwuid(os.getuid()).pw_shell,
        XDG_RUNTIME_DIR=str(root),
        XDG_CONFIG_HOME=str(root / "config"), XDG_STATE_HOME=str(root / "state"),
        XDG_CACHE_HOME=str(root / "cache"), XDG_DATA_HOME=str(root / "data"),
        DBUS_SYSTEM_BUS_ADDRESS=f"unix:path={root}/bus",
        DBUS_SESSION_BUS_ADDRESS=f"unix:path={root}/bus", PULSE_SERVER=f"unix:{root}/pulse",
        PATH=f"{shims}:{binaries}:{env['PATH']}", GREETD_SOCK=str(root / "greetd"),
        STILRA_GREETER_USERS=user, WM_TEST_EVDEV=f"keyboard:journey:{root}/keyboard",
        STILRA_SESSION_BACKEND="headless", STILRA_HEADLESS_RENDERER=renderer,
        WM_VK_RENDER_NODE="0", VK_LOADER_DRIVERS_SELECT="lvp_icd*", LIBGL_ALWAYS_SOFTWARE="1",
        WM_TEST_ANIMATIONS="off", MOZ_ENABLE_WAYLAND="1", GDK_BACKEND="wayland",
        WM_BENCH_SIZE="1920x1080", XDG_PICTURES_DIR=str(root / "Pictures"),
        QT_QPA_PLATFORM="wayland", WM_TERMINAL="alacritty",
    )
    for name in ("systemctl", "dbus-update-activation-environment"):
        assert Path(shutil.which(name, path=env["PATH"])) == shims / name
    config = root / "config/stilra/config"
    config.parent.mkdir(parents=True)
    pictures = root / "wallpapers"
    pictures.mkdir()
    (pictures / "blue.ppm").write_bytes(b"P6\n2 1\n255\n" + bytes((34, 96, 142)) * 2)
    config.write_text("output {\n scale = 1.15\n}\npanel {\n dock = files\n}\n" +
                      f"wallpaper {{\n path = {pictures}\n mode = fill\n interval = 1h\n}}\n")
    alacritty = config.parents[1] / "alacritty"
    alacritty.mkdir()
    (alacritty / "alacritty.toml").write_text("[window]\nopacity = 0.7\nblur = true\n")
    entries = root / "data/applications"
    entries.mkdir(parents=True)
    shutil.copy(Path(__file__).resolve().parents[2] / "packages/file-manager/files/data/files.desktop", entries)
    mesa = Path(os.environ["WM_APPS_MESA"])
    env["VK_DRIVER_FILES"] = str(next((mesa / "share/vulkan/icd.d").glob("lvp_icd.*.json")))
    os.mkfifo(root / "keyboard")
    return env


def exchange(peer, stream, kind, reply):
    size, = struct.unpack("=I", stream.read(4))
    message = json.loads(stream.read(size))
    assert message["type"] == kind, message["type"]
    payload = json.dumps(reply).encode()
    peer.sendall(struct.pack("=I", len(payload)) + payload)
    return message


def greeter(stack, env, renderer):
    process = child(stack, [
        "wm", "--backend", "headless", "--socket", "journey-greeter", "--size", "800x600",
        "--renderer", renderer, "--greeter", shutil.which("stilra-greeter", path=env["PATH"]),
    ], env)
    for line in process.stdout:
        if line.strip() == b"drawn":
            return process
    raise AssertionError(f"greeter exited {process.wait()}")


def login(root, stack, env, renderer):
    server = stack.enter_context(socket.socket(socket.AF_UNIX))
    server.bind(env["GREETD_SOCK"])
    server.listen(1)
    process = greeter(stack, env, renderer)
    with (root / "keyboard").open("wb", buffering=0) as keyboard:
        for code in (20, 18, 31, 20, 28):  # test, Enter
            for kind, key, value in ((1, code, 1), (1, code, 0), (0, 0, 0)):
                keyboard.write(struct.pack("<qqHHi", 1, 0, kind, key, value))
    success = {"type": "success"}
    with server.accept()[0] as peer, peer.makefile("rb") as stream:
        prompt = {"type": "auth_message", "auth_message_type": "secret", "auth_message": "Password:"}
        assert exchange(peer, stream, "create_session", prompt)["username"] == env["USER"]
        assert exchange(peer, stream, "post_auth_message_response", success)["response"] == "test"
        request = exchange(peer, stream, "start_session", success)
    assert process.wait() == 0
    command = shlex.split(" ".join(request["cmd"]))
    assert command == ["stilra-session"], command
    frames = root / "frames"
    frames.mkdir()
    env["WM_TEST_ANIMATION_FRAMES"] = str(frames)
    return child(stack, command, env | dict(item.split("=", 1) for item in request["env"]))


def run(root, binaries, renderer):
    with ExitStack() as stack:
        env = environment(root, binaries, renderer)
        logs = stack.enter_context(LogGuard(Path(env["XDG_STATE_HOME"]) / "stilra/logs"))
        # No service directories: bus activation cannot discover host services.
        config = root / "bus.conf"
        config.write_text(f'<busconfig><type>session</type><listen>unix:path={root}/bus</listen><auth>EXTERNAL</auth>'
                          '<policy context="default"><allow send_destination="*"/><allow receive_sender="*"/>'
                          '<allow own="*"/></policy></busconfig>')
        bus = child(stack, ["dbus-daemon", f"--config-file={config}", "--nofork",
                            "--print-address=1", "--address=" + env["DBUS_SESSION_BUS_ADDRESS"]], env)
        assert bus.stdout.readline().decode().startswith(env["DBUS_SESSION_BUS_ADDRESS"] + ",")
        session = login(root, stack, env, renderer)
        display = session.stdout.readline().decode().strip()
        assert display == f"wayland-stilra-{session.pid}", display
        env["WAYLAND_DISPLAY"] = display
        applications(Desktop(env, stack, logs))
        logs.begin("log out")
        with (root / "keyboard").open("wb", buffering=0) as keyboard:
            for key, value in ((125, 1), (42, 1), (18, 1), (18, 0), (42, 0), (125, 0)):
                keyboard.write(struct.pack("<qqHHi", 2, 0, 1, key, value))
            keyboard.write(struct.pack("<qqHHi", 2, 0, 0, 0, 0))
        assert session.wait() == 0
        calls = [row.split() for row in (root / "activation").read_text().splitlines()]
        imported = calls[0][2:]
        assert {"SHELL", "PATH", "WAYLAND_DISPLAY", "XCURSOR_THEME"} <= set(imported)
        assert calls == [
            ["dbus-update-activation-environment", "--systemd", *imported],
            ["systemctl", "--user", "stop", "graphical-session.target"],
            ["dbus-update-activation-environment", *(key + "=" for key in imported)],
            ["systemctl", "--user", "unset-environment", *imported],
        ]
        logs.begin("return to greeter")
        greeter(stack, env, renderer)
        problems = subprocess.check_output(
            ["bash", Path(__file__).resolve().parents[1] / "dev/stilra-logs", "--problems", "--level", "error"],
            env=env, text=True,
        )
        assert "level=Error" not in problems, problems


def timeout(*_):
    raise TimeoutError("journey event deadline expired")


if __name__ == "__main__":
    signal.signal(signal.SIGALRM, timeout)
    for renderer in ("software", "vulkan"):
        started = time.monotonic()
        with tempfile.TemporaryDirectory(prefix="stilra-journey-") as home:
            signal.alarm(90)
            run(Path(home), Path(sys.argv[1]).resolve(), renderer)
            signal.alarm(0)
        print(f"{renderer} {time.monotonic() - started:.2f}s", flush=True)
