"""Sample real desktop processes in private sessions with two release snapshots."""

import argparse
from contextlib import ExitStack, closing
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
from unittest.mock import patch

from jeepney import HeaderFields, MessageType, new_method_return
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

sys.dont_write_bytecode = True
from bench_paths import SCRIPTS
from bench_deadline import scenario_deadline
from bench_session import wallpaper_image
from bench_proc_memory import snapshot

sys.path.insert(0, str(SCRIPTS / "journey"))
import host
from desktop import Desktop
from files_fixture import fixture_png
from polkit_cases import AUTHORITY, LOGIN
from session_env import environment
from sharing import prepare, start_audio_video, start_buses, start_frontend


SIZES = ("1920x1080", "5120x1440")
RENDERERS = ("software", "vulkan")
SETTLE_SECONDS = 0.25
COMPONENTS = {
    "wm",
    "wm-portal",
    "wallpaper",
    "panel",
    "osd",
    "lock",
    "stilra-greeter",
    "stilra-polkit",
    "stilra-session",
    "files",
    "screenshot",
    "wm-calibrate",
}


def wait_for_authentication_agent(authority, expected):
    while True:
        message = authority.receive(timeout=10)

        if message.header.message_type != MessageType.method_call:
            continue

        member = message.header.fields.get(HeaderFields.member)

        if member == "GetSessionByPID":
            authority.send(new_method_return(message, "o", ("/session",)))
        elif member == "Get" and message.body == (LOGIN + ".Session", "Id"):
            authority.send(new_method_return(message, "v", (("s", "ram"),)))
        elif member == expected:
            authority.send(new_method_return(message))
            return


def log_time(path, *markers):
    for line in path.read_bytes().splitlines():
        if all(marker in line for marker in markers):
            return int(line.split(b"mono_ns=", 1)[1].split()[0])

    raise AssertionError((path, markers))


def measure(root, binaries, renderer, size):
    with ExitStack() as stack:
        env = environment(root, binaries, renderer)
        pause = root / "pause-recording"
        pause.touch()
        env.update(
            STILRA_HEADLESS_SIZE=size, WM_BENCH_SIZE=size, WM_TEST_ANIMATION_FRAMES_PAUSE=str(pause)
        )
        wallpaper = root / "wallpapers"
        (wallpaper / "blue.ppm").unlink()
        wallpaper_image(binaries / "wm-bench", wallpaper, size)
        prepare(root, env)
        logs = stack.enter_context(
            host.LogGuard(
                Path(env["XDG_STATE_HOME"]) / "stilra/logs", daemon_warnings=host.DAEMON_WARNINGS
            )
        )
        start_buses(stack, root, env)
        authority = stack.enter_context(
            closing(open_dbus_connection(env["DBUS_SYSTEM_BUS_ADDRESS"]))
        )

        for name in (LOGIN, AUTHORITY):
            assert authority.send_and_get_reply(message_bus.RequestName(name, 4)).body == (1,)

        start_audio_video(stack, env, host.child)
        peer = host.child(stack, [binaries / "examples/panel-fixtures", "nm"], env)
        assert peer.stdout.readline().strip() == b"ready nm"
        roots = []

        def capture(phase, **timings):
            logs.begin(phase)
            active = snapshot(roots, COMPONENTS)

            # Match Stage 2 idle sampling: callbacks may precede the last compositor work.
            while True:
                time.sleep(SETTLE_SECONDS)
                settled = snapshot(roots, COMPONENTS)

                if phase == "greeter" or [
                    row["state"] for row in settled if row["name"] == "wm"
                ] == ["S"]:
                    break

            return dict(phase=phase, active=active, settled=settled, **timings)

        real_greeter = host.greeter
        rows = []

        def greeter(session_stack, session_env, renderer, child):
            def sized_child(child_stack, argv, child_env):
                argv[argv.index("--size") + 1] = size
                return child(child_stack, argv, child_env)

            start = time.monotonic_ns()
            process = real_greeter(session_stack, session_env, renderer, sized_child)
            drawn = time.monotonic_ns() - start
            roots.append(process.pid)
            rows.append(capture("greeter", greeter_drawn_ns=drawn))
            roots.clear()

            return process

        with patch.object(host, "greeter", greeter):
            session = host.login(root, stack, env, renderer)

        roots.append(session.pid)
        env["WAYLAND_DISPLAY"] = session.stdout.readline().decode().strip()
        assert env["WAYLAND_DISPLAY"] == f"wayland-stilra-{session.pid}"
        wait_for_authentication_agent(authority, "RegisterAuthenticationAgent")
        start_frontend(stack, env, host.child)
        desktop = Desktop(env, stack, logs)
        desktop.mapped(b'namespace="panel"')
        desktop.mapped(b'namespace="wallpaper"')
        selection = f'category=renderer renderer="{renderer}" backend="headless"'
        assert selection in desktop.log.read_text(), "headless renderer selection failed"
        wallpaper_log = next(desktop.log.parent.rglob("wallpaper.log"))
        wallpaper_map = log_time(desktop.log, b'namespace="wallpaper"', b"msg=first map")
        wallpaper_start = log_time(wallpaper_log, b"msg=starting")
        rows.append(capture("idle", wallpaper_map_ns=wallpaper_map - wallpaper_start))

        pictures = root / "photos"
        pictures.mkdir()

        for index in range(32):
            (pictures / f"{index:02}.png").write_bytes(fixture_png((235, index, 161)))

        files = host.child(
            stack, ["files", pictures], env | {"WM_FILES_TRACE": "1"}, stderr=subprocess.PIPE
        )
        roots.append(files.pid)
        desktop.mapped(rb'app_id=Some\("files"\)')
        desktop.key("Ctrl+2")

        for line in files.stderr:
            if line.startswith(b"files-thumbnails-filled"):
                break
        else:
            raise RuntimeError("Files exited before filling thumbnails")

        rows.append(capture("thumbnails"))
        desktop.key("Super+n")
        rows.append(capture("panel-popup"))
        desktop.key("Escape")
        start = time.monotonic_ns()
        desktop.key("Print")
        desktop.mapped(b'namespace="screenshot"')
        rows.append(capture("screenshot", screenshot_map_ns=time.monotonic_ns() - start))
        desktop.pointer("drag left 230 230", "move 460 460", "button left up")
        paste = host.child(
            stack,
            [
                "wl-paste",
                "--type",
                "image/png",
                "--watch",
                "sh",
                "-c",
                'if [ "$CLIPBOARD_STATE" = data ]; then cat >/dev/null && echo copied; fi',
            ],
            env,
        )
        desktop.key("Ctrl+c")
        assert paste.stdout.readline() == b"copied\n"
        assert desktop.run("wl-paste", "--type", "image/png").startswith(b"\x89PNG\r\n\x1a\n")
        desktop.key("Escape")
        copied = capture("screenshot-clipboard")
        assert any(row["name"] == "screenshot" for row in copied["settled"])
        rows.append(copied)
        paste.terminate()
        paste.wait(timeout=10)
        desktop.run("wl-copy", "--clear")

        for index in range(4):
            app_id = f"ram-foot-{index}"
            host.child(stack, ["foot", f"--app-id={app_id}", "cat"], env)
            desktop.mapped(app_id.encode())

        desktop.key("Super+2", "Super+1")
        rows.append(capture("five-windows"))
        desktop.key("Super+d")

        for name, args, label in (
            ("osd", ["power"], b'namespace="osd-power"'),
            ("wm-calibrate", [], b"wm-calibrate"),
        ):
            process = host.child(stack, [name, *args], env)
            roots.append(process.pid)
            desktop.mapped(label)
            rows.append(capture(name))
            desktop.key("Escape")
            process.wait(timeout=10)
            roots.pop()

        lock = host.child(stack, ["lock"], env | {"LOCK_HELPER": shutil.which("true")})
        roots.append(lock.pid)
        assert b"drawn\n" in iter(lock.stdout.readline, b"")
        rows.append(capture("lock"))
        desktop.key("a", "Return")
        assert lock.wait(timeout=10) == 0

        logs.begin("log out")

        with closing(host.Fake(root / "keyboard")) as keyboard:
            keyboard.send(
                2_000_000, (1, 125, 1), (1, 42, 1), (1, 18, 1), (1, 18, 0), (1, 42, 0), (1, 125, 0)
            )

        wait_for_authentication_agent(authority, "UnregisterAuthenticationAgent")
        assert session.wait(timeout=10) == 0
        return rows


def scenarios(pairs, versions):
    for pair in range(1, pairs + 1):
        order = versions if pair % 2 else versions[::-1]

        for size in SIZES:
            for renderer in RENDERERS:
                for version, binaries in order:
                    yield dict(
                        pair=pair,
                        size=size,
                        renderer=renderer,
                        version=version,
                        binaries=str(binaries),
                    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path)
    parser.add_argument("candidate", nargs="?", type=Path)
    parser.add_argument("--pairs", type=int, default=8, choices=range(1, 101), metavar="N")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--resume", action="store_true", help="continue a matching JSONL run")
    args = parser.parse_args()
    versions = [("base", args.base.resolve())]

    if args.candidate:
        versions.append(("candidate", args.candidate.resolve()))

    pending = iter(scenarios(args.pairs, versions))

    if args.resume:
        with args.output.open() as completed:
            for line in completed:
                row = json.loads(line)
                expected = next(pending, None)

                if expected is None or any(row[key] != value for key, value in expected.items()):
                    parser.error("output prefix does not match the requested run")

    with args.output.open("a" if args.resume else "x") as output:
        for scenario in pending:
            print(
                *(scenario[key] for key in ("pair", "size", "renderer", "version")),
                file=sys.stderr,
                flush=True,
            )

            with (
                tempfile.TemporaryDirectory(prefix="ram-") as directory,
                scenario_deadline(90, label="RAM session"),
            ):
                rows = measure(
                    Path(directory),
                    Path(scenario["binaries"]),
                    scenario["renderer"],
                    scenario["size"],
                )

            print(json.dumps(dict(**scenario, rows=rows)), file=output, flush=True)


if __name__ == "__main__":
    main()
