"""Sample real desktop processes in private sessions with two release snapshots."""

import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from threading import Event, Thread
import time

sys.dont_write_bytecode = True
from bench_paths import SCRIPTS
from bench_deadline import scenario_deadline
from bench_session import wallpaper_image
from bench_proc_memory import sample_tree, snapshot

sys.path.insert(0, str(SCRIPTS / "journey"))
import host
from bench_ram_capture import screenshot_rows
from bench_ram_greeter import measure_greeter
from bench_ram_inputs import COMPONENTS, missing_binaries
from bench_ram_services import (
    capture_notification,
    capture_portal,
    log_time,
    send_notifications,
    start_services,
    wait_for_authentication_agent,
    watcher_times,
)
from desktop import Desktop
from files_fixture import fixture_png
from input_devices import Fake
from session_env import environment
from sharing import prepare, start_frontend


SIZES = ("1920x1080", "5120x1440")
RENDERERS = ("software", "vulkan")
SETTLE_SECONDS = 0.25


def measure(root, binaries, renderer, size, watchers, slideshow, screenshot=True):
    with ExitStack() as stack:
        # An exact-wallpaper case makes the environment write wallpapers/blue.ppm.
        env = environment(root, binaries, renderer, cases=("launcher",))
        pause = root / "pause-recording"
        pause.touch()
        frames = root / "frames"
        frames.mkdir()
        env.update(
            STILRA_HEADLESS_SIZE=size,
            WM_BENCH_SIZE=size,
            WM_TEST_ANIMATION_FRAMES=str(frames),
            WM_TEST_ANIMATION_FRAMES_PAUSE=str(pause),
        )

        if watchers:
            env["WM_BENCH_WATCHERS"] = "1"

        # The wallpaper reads the whole directory: the generated desktop.ppm,
        # plus blue.ppm renamed to next.ppm as the slideshow's second image.
        wallpaper = root / "wallpapers"
        config = root / "config/stilra/config"
        settings = config.read_text().replace(
            f"path = {wallpaper / 'blue.ppm'}", f"path = {wallpaper}"
        )

        if slideshow:
            settings = settings.replace("interval = 1h", "interval = 1h\n order = sorted")
            (wallpaper / "blue.ppm").rename(wallpaper / "next.ppm")
        else:
            (wallpaper / "blue.ppm").unlink()

        config.write_text(settings)

        wallpaper_image(binaries / "wm-bench", wallpaper, size)
        prepare(root, env)
        logs = stack.enter_context(
            host.LogGuard(
                Path(env["XDG_STATE_HOME"]) / "stilra/logs", daemon_warnings=host.DAEMON_WARNINGS
            )
        )
        authority, pulse_events, bus_events = start_services(stack, root, env, binaries, host.child)
        # Include D-Bus services reparented to the private PID namespace's init.
        roots = [1]
        stop_tree = Event()
        peaks = {}
        monitor = Thread(target=sample_tree, args=(roots, COMPONENTS, stop_tree, peaks))
        monitor.start()
        stack.callback(monitor.join)
        stack.callback(stop_tree.set)

        def capture(phase, **timings):
            logs.begin(phase)
            active = snapshot(roots, COMPONENTS)

            # Match Stage 2 idle sampling: callbacks may precede the last compositor work.
            while True:
                time.sleep(SETTLE_SECONDS)
                settled = snapshot(roots, COMPONENTS)

                if [row["state"] for row in settled if row["name"] == "wm"] == ["S"]:
                    break

            return dict(phase=phase, active=active, settled=settled, **timings)

        rows = []

        greeter_start = 0

        def observe(event):
            nonlocal greeter_start

            if event == "greeter exec":
                greeter_start = time.monotonic_ns()
            elif event == "greeter frame":
                drawn = time.monotonic_ns() - greeter_start
                rows.append(capture("greeter", greeter_drawn_ns=drawn))

        session = host.login(root, stack, env, renderer, size=size, observe=observe)

        env["WAYLAND_DISPLAY"] = session.stdout.readline().decode().strip()
        ready = time.monotonic_ns()
        assert env["WAYLAND_DISPLAY"] == f"wayland-stilra-{session.pid}"
        registered = wait_for_authentication_agent(authority, "RegisterAuthenticationAgent")
        start_frontend(stack, env, host.child)
        desktop = Desktop(env, stack, logs)
        desktop.mapped(b'namespace="panel"')
        desktop.mapped(b'namespace="wallpaper"')
        selection = f'category=renderer renderer="{renderer}" backend="headless"'
        assert selection in desktop.log.read_text(), "headless renderer selection failed"
        wallpaper_log = next(desktop.log.parent.rglob("wallpaper.log"))
        wallpaper_map = log_time(desktop.log, b'namespace="wallpaper"', b"msg=first map")
        wallpaper_start = log_time(wallpaper_log, b"msg=starting")
        session_log = next(desktop.log.parent.rglob("stilra-session.log"))
        session_start = log_time(session_log, b"msg=starting")
        watcher_metrics = watcher_times(pulse_events, bus_events, session_start) if watchers else {}
        rows.append(
            capture(
                "idle",
                session_ready_ns=ready - session_start,
                polkit_registered_ns=registered - session_start,
                wallpaper_map_ns=wallpaper_map - wallpaper_start,
                **watcher_metrics,
            )
        )

        rows.append(capture_portal(env, capture))
        rows.append(capture_notification(env, desktop, capture))

        pictures = root / "photos"
        pictures.mkdir()

        for index in range(32):
            (pictures / f"{index:02}.png").write_bytes(fixture_png((235, index, 161)))

        files = host.child(
            stack, ["files", pictures], env | {"WM_FILES_TRACE": "1"}, stderr=subprocess.PIPE
        )
        desktop.mapped(rb'app_id=Some\("files"\)')
        desktop.key("Ctrl+2")

        for line in files.stderr:
            if line.startswith(b"files-thumbnails-filled"):
                break
        else:
            raise RuntimeError("Files exited before filling thumbnails")

        rows.append(capture("thumbnails"))

        send_notifications(env, 3)
        rows.append(capture("notifications"))
        desktop.key("Super+n")
        rows.append(capture("panel-popup"))
        desktop.key("Escape")

        if screenshot:
            rows.extend(screenshot_rows(stack, desktop, host.child, capture, size))

        for index in range(4):
            app_id = f"ram-foot-{index}"
            host.child(stack, ["foot", f"--app-id={app_id}", "cat"], env)
            desktop.mapped(app_id.encode())

        desktop.key("Super+2", "Super+1")
        rows.append(capture("five-windows"))
        (authority_file,) = root.glob("wm-X*-*.auth")
        compositor = authority_file.stem.rsplit("-", 1)[1]
        xclient = host.child(stack, ["wm-bench", "xsurface", compositor, "keys", "0"], env)
        assert xclient.stdout.readline().startswith(b"connect ")
        assert xclient.stdout.readline().startswith(b"enter")
        rows.append(capture("xwayland"))
        desktop.key("Super+d")

        for name, args, label in (
            ("osd", ["power"], b'namespace="osd-power"'),
            ("wm-calibrate", [], b"wm-calibrate"),
        ):
            start = time.monotonic_ns()
            process = host.child(stack, [name, *args], env)
            desktop.mapped(label)
            rows.append(capture(name, map_ns=time.monotonic_ns() - start))
            desktop.key("Escape")
            process.wait(timeout=10)

        start = time.monotonic_ns()
        lock = host.child(stack, ["lock"], env | {"LOCK_HELPER": shutil.which("true")})
        assert b"drawn\n" in iter(lock.stdout.readline, b"")
        rows.append(capture("lock", drawn_ns=time.monotonic_ns() - start))
        desktop.key("a", "Return")
        assert lock.wait(timeout=10) == 0

        files.terminate()
        files.wait(timeout=10)
        rows.append(capture("files-exited"))

        logs.begin("log out")

        with closing(Fake(root / "keyboard")) as keyboard:
            keyboard.send(
                2_000_000, (1, 125, 1), (1, 42, 1), (1, 18, 1), (1, 18, 0), (1, 42, 0), (1, 125, 0)
            )

        wait_for_authentication_agent(authority, "UnregisterAuthenticationAgent")
        assert session.wait(timeout=10) == 0
        remaining = snapshot(roots, COMPONENTS)
        rows.append(dict(phase="logged-out", active=remaining))
        stop_tree.set()
        monitor.join()

        return rows, list(peaks.values())


def scenarios(pairs, versions, options):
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
                        **options,
                    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path)
    parser.add_argument("candidate", nargs="?", type=Path)
    parser.add_argument("--pairs", type=int, default=8, choices=range(1, 101), metavar="N")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--resume", action="store_true", help="continue a matching JSONL run")
    parser.add_argument("--watchers", action="store_true", help="time watcher and NM setup")
    parser.add_argument("--slideshow", action="store_true", help="measure slideshow idle")
    parser.add_argument("--greeter-only", action="store_true", help="stop at the greetd handoff")
    parser.add_argument("--pixels", action="store_true", help="hash the visible greeter frame")
    parser.add_argument(
        "--redraws", action="store_true", help="time greeter input after caret idle"
    )
    parser.add_argument("--photo", action="store_true", help="load a private greeter wallpaper")
    parser.add_argument(
        "--skip-screenshot", action="store_true", help="omit the screenshot editor phases"
    )
    args = parser.parse_args()

    if (args.pixels or args.redraws or args.photo) and not args.greeter_only:
        parser.error("--pixels, --redraws, and --photo require --greeter-only")

    if args.greeter_only and (args.slideshow or args.watchers):
        parser.error("--greeter-only ends before slideshow and watcher startup")

    if not args.greeter_only and not shutil.which("Xwayland"):
        parser.error("Xwayland is required on the sandbox PATH")

    versions = [("base", args.base.resolve())]

    if args.candidate:
        versions.append(("candidate", args.candidate.resolve()))

    for _, directory in versions:
        if reason := missing_binaries(directory):
            parser.error(reason)

    option_names = ("watchers", "slideshow", "greeter_only", "pixels", "redraws", "photo")
    options = {name: True for name in option_names if getattr(args, name)}
    pending = scenarios(args.pairs, versions, options)

    if args.resume:
        with args.output.open() as completed:
            for line in completed:
                row = json.loads(line)
                expected = next(pending, None)

                if expected is None or any(
                    row.get(key) != value for key, value in expected.items()
                ):
                    parser.error("output prefix does not match the requested run")

                if any(bool(row.get(key)) != bool(expected.get(key)) for key in option_names):
                    parser.error("output prefix uses different scenario options")

    with args.output.open("a" if args.resume else "x") as output:
        for scenario in pending:
            started_at_ns = time.time_ns()
            print(
                *(scenario[key] for key in ("pair", "size", "renderer", "version")),
                file=sys.stderr,
                flush=True,
            )

            with (
                tempfile.TemporaryDirectory(prefix="ram-") as directory,
                scenario_deadline(90, label="RAM session"),
            ):
                inputs = (
                    Path(directory),
                    Path(scenario["binaries"]),
                    scenario["renderer"],
                    scenario["size"],
                )

                if args.greeter_only:
                    rows, peaks = measure_greeter(*inputs, args.pixels, args.redraws, args.photo)
                else:
                    rows, peaks = measure(
                        *inputs, args.watchers, args.slideshow, not args.skip_screenshot
                    )

            result = dict(
                **scenario,
                rows=rows,
                peaks=peaks,
                started_at_ns=started_at_ns,
                finished_at_ns=time.time_ns(),
            )
            print(json.dumps(result), file=output, flush=True)


if __name__ == "__main__":
    main()
