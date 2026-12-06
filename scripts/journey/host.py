"""Drive the real greeter and session on a private headless display."""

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
from contextlib import ExitStack, closing
from pathlib import Path

from desktop import CASES, Desktop
from drag_cadence import check_drag_cadence
from failure_report import report
from greeter_cases import exchange, greeter
from input_devices import Fake
from log_guard import LogGuard
from pulse_case import pulse
from sharing import DAEMON_WARNINGS, prepare, start_audio_video, start_buses, start_frontend
from visuals import first_map


def child(stack, argv, env, *, stderr=None):
    process = subprocess.Popen(argv, env=env, stdout=subprocess.PIPE, stderr=stderr)

    def stop():
        if process.poll() is None:
            process.terminate()

        process.wait(timeout=10)

    stack.callback(stop)

    return process


def environment(root, binaries, renderer):
    env = {
        key: os.environ[key]
        for key in (
            "PATH",
            "LD_LIBRARY_PATH",
            "FONTCONFIG_FILE",
            "XDG_DATA_DIRS",
            "VK_DRIVER_FILES",
            "XCURSOR_PATH",
        )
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
            "#!/bin/sh\n"
            'test "$DBUS_SESSION_BUS_ADDRESS" = "unix:path=$HOME/bus" || exit 75\n'
            'printf "%s %s\\n" "${0##*/}" "$*" >> "$HOME/activation"\n'
        )
        path.chmod(0o700)

    env.update(
        HOME=str(root),
        USER=user,
        LOGNAME=user,
        SHELL=pwd.getpwuid(os.getuid()).pw_shell,
        XDG_RUNTIME_DIR=str(root),
        XDG_CONFIG_HOME=str(root / "config"),
        XDG_STATE_HOME=str(root / "state"),
        XDG_CACHE_HOME=str(root / "cache"),
        XDG_DATA_HOME=str(root / "data"),
        DBUS_SYSTEM_BUS_ADDRESS=f"unix:path={root}/system-bus",
        DBUS_SESSION_BUS_ADDRESS=f"unix:path={root}/bus",
        PULSE_SERVER=f"unix:{root}/pulse",
        PATH=f"{shims}:{binaries}:{env['PATH']}",
        GREETD_SOCK=str(root / "greetd"),
        STILRA_GREETER_USERS=user,
        WM_TEST_EVDEV=f"keyboard:journey:{root}/keyboard,touchpad:Journey Pad:{root}/touchpad",
        STILRA_SESSION_BACKEND="headless",
        STILRA_HEADLESS_RENDERER=renderer,
        WM_TEST_ANIMATIONS="off",
        MOZ_ENABLE_WAYLAND="1",
        GDK_BACKEND="wayland",
        WM_BENCH_SIZE="1920x1080",
        XDG_PICTURES_DIR=str(root / "Pictures"),
        QT_QPA_PLATFORM="wayland",
        WM_LAUNCHER="lookapp",
        WM_PANEL_BACKLIGHT_ROOT=str(root / "backlight"),
    )

    for name in ("systemctl", "dbus-update-activation-environment"):
        assert Path(shutil.which(name, path=env["PATH"])) == shims / name

    config = root / "config/stilra/config"
    config.parent.mkdir(parents=True)
    pictures = root / "wallpapers"
    pictures.mkdir()
    (pictures / "blue.ppm").write_bytes(b"P6\n2 1\n255\n" + bytes((34, 96, 142)) * 2)
    config.write_text(
        "terminal = alacritty\noutput {\n scale = 1.15\n}\npanel {\n dock = files\n}\n"
        + f"wallpaper {{\n path = {pictures}\n mode = fill\n interval = 1h\n}}\n"
    )
    alacritty = config.parents[1] / "alacritty"
    alacritty.mkdir()
    (alacritty / "alacritty.toml").write_text("[window]\nopacity = 0.7\nblur = true\n")
    entries = root / "data/applications"
    entries.mkdir(parents=True)
    shutil.copy(
        Path(__file__).resolve().parents[2] / "packages/file-manager/files/data/files.desktop",
        entries,
    )
    mesa = Path(os.environ["WM_APPS_MESA"])
    env["__EGL_VENDOR_LIBRARY_FILENAMES"] = str(mesa / "share/glvnd/egl_vendor.d/50_mesa.json")
    env["LIBGL_DRIVERS_PATH"] = str(mesa / "lib/dri")
    nodes = sorted(Path("/dev/dri").glob("renderD[0-9]*"))
    node = str(nodes[0]) if nodes else "0"
    env["WM_VK_RENDER_NODE"] = node
    drivers = mesa / "share/vulkan/icd.d"
    env["VK_DRIVER_FILES"] = ":".join(
        map(str, sorted(drivers.glob("*.json" if nodes else "lvp_icd*.json")))
    )

    if not nodes:
        env["LIBGL_ALWAYS_SOFTWARE"] = "1"

    print(f"{renderer} render node {node}", flush=True)
    os.mkfifo(root / "keyboard")
    os.mkfifo(root / "touchpad")

    return env


def login(root, stack, env, renderer):
    server = stack.enter_context(socket.socket(socket.AF_UNIX))
    server.bind(env["GREETD_SOCK"])
    server.listen(1)
    process = greeter(stack, env, renderer, child)

    with (root / "keyboard").open("wb", buffering=0) as keyboard:
        for code in (20, 18, 31, 20, 28):  # test, Enter
            for kind, key, value in ((1, code, 1), (1, code, 0), (0, 0, 0)):
                keyboard.write(struct.pack("<qqHHi", 1, 0, kind, key, value))

    success = {"type": "success"}

    with server.accept()[0] as peer, peer.makefile("rb") as stream:
        prompt = {
            "type": "auth_message",
            "auth_message_type": "secret",
            "auth_message": "Password:",
        }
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


def run(root, binaries, renderer, cases, wide=False):
    setup = time.monotonic()

    with ExitStack() as stack:
        env = environment(root, binaries, renderer)

        if "windows" in cases:
            del env["WM_TEST_ANIMATIONS"]

            if wide:
                env.update(STILRA_HEADLESS_SIZE="5120x1440", WM_BENCH_SIZE="5120x1440")

            if wide and renderer == "vulkan" and env["WM_VK_RENDER_NODE"] != "0":
                env.update(
                    WM_BENCH_COMPOSE="1",
                    WM_TEST_KMS_TRACE=str(root / "trace"),
                    WM_TEST_ANIMATION_FRAMES_PAUSE=str(root / "frames.pause"),
                )

        logs = stack.enter_context(
            LogGuard(Path(env["XDG_STATE_HOME"]) / "stilra/logs", daemon_warnings=DAEMON_WARNINGS)
        )

        if "lock" in cases:
            (logs.directories[0] / "wm.log.1").write_text(
                "wall=1.000000000 mono_ns=1 pid=1 level=Warn component=wm "
                "category=config msg=old session config warning\n"
            )

        prepare(root, env)
        start_buses(stack, root, env)
        start_audio_video(stack, env, child)
        fixtures = binaries / "examples/panel-fixtures"
        peers = child(stack, [fixtures, "nm", "bluez", "power", "mpris"], env)
        ready = []

        for row in peers.stdout:
            if row.startswith(b"ready "):
                ready.append(row.strip().split()[1])

            if sorted(ready) == [b"bluez", b"mpris", b"nm", b"power", b"power"]:
                break

        audio = stack.enter_context(pulse(env)) if "panel-dashboard" in cases else None
        session = login(root, stack, env, renderer)
        display = session.stdout.readline().decode().strip()
        assert display == f"wayland-stilra-{session.pid}", display
        env["WAYLAND_DISPLAY"] = display
        start_frontend(stack, env, child)
        desktop = Desktop(env, stack, logs)
        desktop.audio = audio
        desktop.mapped(b'namespace="panel"')
        selection = f'category=renderer renderer="{renderer}" backend="headless"'
        selected = next(row for row in desktop.log.read_text().splitlines() if selection in row)
        print(selected.split("category=renderer ", 1)[1], flush=True)
        print(f"{renderer} {' '.join(cases)} setup {time.monotonic() - setup:.2f}s", flush=True)

        for case in cases:
            started = time.monotonic()
            logs.begin(case)

            try:
                CASES[case](desktop)
            except Exception as error:
                error.add_note(f"{renderer} {case}: {logs.step}")
                raise
            finally:
                print(f"{renderer} {case} {time.monotonic() - started:.2f}s", flush=True)

        files = None

        if "lock" in cases:
            logs.begin("open Files before logout")
            started = time.monotonic_ns()
            files = child(stack, ["files", root], env)
            first_map(desktop, rb'app_id=Some\("files"\)', started)

        logs.begin("log out")

        # The compositor can close the device as soon as the logout binding fires.
        with closing(Fake(root / "keyboard")) as keyboard:
            keyboard.send(
                2_000_000, (1, 125, 1), (1, 42, 1), (1, 18, 1), (1, 18, 0), (1, 42, 0), (1, 125, 0)
            )

        assert session.wait() == 0

        if files is not None:
            assert files.wait() == 0
            logs.begin("check logout diagnostics")
            cli = Path(__file__).resolve().parents[1] / "dev/stilra-logs"
            problems = desktop.run("bash", cli, "--problems")
            assert problems.startswith(f"Session {display} |".encode()), problems
            assert b"level=Warn" not in problems and b"level=Error" not in problems, problems

        if "WM_TEST_KMS_TRACE" in env:
            check_drag_cadence(desktop)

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
        greeter(stack, env, renderer, child)
        logs.begin("inspect and bundle diagnostics")
        logs_cli = Path(__file__).resolve().parents[1] / "dev/stilra-logs"
        subprocess.run(["bash", logs_cli, "--bundle", root / "logs.tar.gz"], check=True, env=env)
        assert (root / "logs.tar.gz").stat().st_size > 0
        problems = subprocess.check_output(
            [
                "bash",
                Path(__file__).resolve().parents[1] / "dev/stilra-logs",
                "--problems",
                "--level",
                "error",
            ],
            env=env,
            text=True,
        )
        assert "level=Error" not in problems, problems


def timeout(*_):
    raise TimeoutError("journey event deadline expired")


def worker(binaries, renderer, case, *options):
    signal.signal(signal.SIGALRM, timeout)

    with tempfile.TemporaryDirectory(prefix="stilra-journey-") as home:
        signal.alarm(90)
        run(Path(home), binaries, renderer, [case], wide="--wide" in options)
        signal.alarm(0)


def suite(binaries, cases):
    from concurrent.futures import ThreadPoolExecutor

    cases = cases or list(CASES)

    if missing := set(cases) - CASES.keys():
        sys.exit(f"unknown journey cases: {sorted(missing)}")

    renderers = os.environ.get("JOURNEY_RENDERERS", "software,vulkan").split(",")

    if set(renderers) - {"software", "vulkan"}:
        sys.exit(f"unknown renderers: {renderers}")

    def isolate(case, renderer, *options):
        argv = [
            "scripts/dev/sandbox",
            sys.executable,
            __file__,
            "--worker",
            binaries,
            renderer,
            case,
            *options,
        ]

        # A passing run prints nothing: setup and timing lines only matter beside a failure.
        with tempfile.TemporaryFile() as logs, tempfile.TemporaryFile() as progress:
            started = time.monotonic()
            result = subprocess.run(argv, stdout=progress, stderr=logs)
            elapsed = time.monotonic() - started

            if result.returncode:
                progress.seek(0)
                logs.seek(0)
                report(renderer, case, result.returncode, progress.read(), logs.read())

            return result.returncode, renderer, case, elapsed

    started = time.monotonic()

    with ThreadPoolExecutor(max_workers=int(os.environ.get("JOURNEY_WORKERS", "2"))) as pool:
        jobs = [pool.submit(isolate, case, renderer) for case in cases for renderer in renderers]

        if "windows" in cases:
            jobs.extend(
                pool.submit(isolate, "windows", renderer, "--wide") for renderer in renderers
            )

        runs = [job.result() for job in jobs]

    failed = any(status for status, *_ in runs)

    if not failed:
        _, renderer, case, slowest = max(runs, key=lambda run: run[3])
        print(
            f"journey ok: {len(runs)} runs in {time.monotonic() - started:.1f} s, "
            f"slowest {renderer} {case} {slowest:.1f} s"
        )

    return int(failed)


if __name__ == "__main__":
    if sys.argv[1] == "--worker":
        worker(Path(sys.argv[2]).resolve(), *sys.argv[3:])
    else:
        sys.exit(suite(Path(sys.argv[1]).resolve(), sys.argv[2:]))
