"""Time real app launches in private headless sessions."""

from contextlib import ExitStack
import os
from pathlib import Path
import re
import subprocess as sp
import tempfile

from bench_build import STARTUP_BINARIES
from bench_deadline import scenario_deadline
import bench_session as bench
from bench_xwayland import XWaylandRun, following
from desktop_core import events
from panel_icons_flow import CENTER_X, DOCK, center, fixture
from session_io import log_lines


STARTUP_SAMPLES = 4
APPLICATIONS = (
    ("Files", ("files",), rb'app_id=Some\("files"\)'),
    ("calibrate", ("wm-calibrate", "--dry-run"), rb'app_id=Some\("wm-calibrate"\)'),
    ("OSD power menu", ("osd", "power"), rb'namespace="osd-power"'),
    ("foot", ("foot", "-o", "cursor.blink=no", "cat"), rb'app_id=Some\("foot"\)'),
    ("Alacritty", ("alacritty", "-e", "cat"), rb'app_id=Some\("Alacritty"\)'),
    ("GTK", ("zenity", "--entry", "--text=Startup"), rb'app_id=Some\("[^"]*zenity'),
    ("Qt", ("kdialog", "--inputbox", "Startup"), rb'app_id=Some\("[^"]*kdialog'),
    ("Firefox", ("firefox", "--offline", "--no-remote"), rb'app_id=Some\("[^"]*firefox'),
    ("Seek", ("stilra-seek",), rb'namespace="stilra-seek"'),
    ("screenshot editor", (), rb'namespace="screenshot"'),
)
STAMP = re.compile(rb"\bmono_ns=(\d+)")
SURFACE = re.compile(rb"\bsurface=(\d+) ")
CLIENT = re.compile(rb"\bclient=(?:Some\()?(InnerClientId \{[^}]+\})")


def first_surface(log, stack, role, start):
    """Return server timestamps for connect, commit and map of one surface."""
    connections = {}
    commits = {}

    for row in log_lines(log, stack):
        stamp = STAMP.search(row)
        client = CLIENT.search(row)

        if not stamp or not client:
            continue

        time = int(stamp[1])

        if row.endswith(b"msg=client connected\n"):
            connections[client[1]] = time
            continue

        surface = SURFACE.search(row)

        if not surface:
            continue

        if row.endswith(b"msg=first commit\n"):
            commits[surface[1]] = time
        elif time >= start and row.endswith(b"msg=first map\n") and re.search(role, row, re.I):
            return connections[client[1]], commits[surface[1]], time


def callback(session):
    client = session.process([session.bench, "surface", "ready-keys"], stdout=sp.PIPE)
    bench.receive(client, "shown")


def application(session, command):
    executable, *args = command
    mesa = Path(os.environ["WM_APPS_MESA"])
    environment = session.env | {
        "GDK_BACKEND": "wayland",
        "QT_QPA_PLATFORM": "wayland",
        "MOZ_ENABLE_WAYLAND": "1",
        "NO_AT_BRIDGE": "1",
        "__EGL_VENDOR_LIBRARY_FILENAMES": str(mesa / "share/glvnd/egl_vendor.d/50_mesa.json"),
        "LIBGL_DRIVERS_PATH": str(mesa / "lib/dri"),
    }

    if not any(Path("/dev/dri").glob("renderD*")):
        environment["LIBGL_ALWAYS_SOFTWARE"] = "1"

    if executable in STARTUP_BINARIES:
        executable = session.bench.with_name(executable)
    elif executable == "firefox":
        profile = Path(environment["XDG_CACHE_HOME"]) / "firefox"
        profile.mkdir(parents=True, exist_ok=True)
        (profile / "user.js").write_text(
            'user_pref("browser.aboutwelcome.enabled", false);\n'
            'user_pref("browser.shell.checkDefaultBrowser", false);\n'
        )
        page = profile / "startup.html"
        page.write_text("<body style='background: green'><h1>Startup</h1></body>")
        args += ["--kiosk", "--profile", profile, page.as_uri()]

    return [executable, *args], environment


def sample(command, role, cache):
    with bench.session(trace=True, cache=cache) as session, ExitStack() as logs:
        callback(session)
        log = Path(session.env["XDG_STATE_HOME"]) / "stilra/logs/wm.log"
        label = command[0] if command else "screenshot editor"

        with scenario_deadline(20, label=f"{label} startup"):
            if command:
                argv, env = application(session, command)
                start = bench.CLOCK()
                session.process(argv, env=env, stdin=sp.PIPE)
            else:
                start = session.send("Print")

            connect, commit, mapped = first_surface(log, logs, role, start)
            capture = session.process(["grim", "-g", "0,0 1x1", "-"], stdout=sp.DEVNULL)

            if capture.wait(timeout=bench.TIMEOUT):
                raise RuntimeError(f"{label} frame capture failed")

            if not command:
                session.send("Escape")

            frame = next(
                stamp for stamp, name, _ in events(session) if name == "frame" and stamp >= mapped
            )

        return connect - start, commit - start, mapped - start, frame - start


def xwayland_sample(cache):
    with bench.session(trace=True, cache=cache) as session:
        callback(session)
        run = XWaylandRun(session, 0, {})
        start = bench.CLOCK()
        _, connect = run.x_client()
        callback(session)
        session.finish()
        trace = run.trace_times()
        request = following(trace, "x_map_request", connect)
        mapped = following(trace, "map", request)
        frame = following(trace, "frame", mapped)
        return connect - start, request - start, mapped - start, frame - start


def panel_sample(cache, key=None, marker=b"popup-frame-ready"):
    with bench.session(cache=cache) as session, scenario_deadline(10, label="panel popup startup"):
        data = Path(session.env["XDG_DATA_HOME"])
        fixture(data)
        config = session.path / "panel-config"
        config.write_text("panel {\n    dock = " + " ".join(DOCK) + "\n}\n")
        env = session.env | {"WM_PANEL_MEASURE": "1", "XDG_DATA_DIRS": str(data)}
        panel = session.process(
            [session.bench.with_name("panel"), "--config", config], env=env, stderr=sp.PIPE
        )
        next(row for row in panel.stderr if row.startswith(b"panel-frame-ready"))

        if key:
            start = session.send(key)
        else:
            pointer = session.process([session.bench, "pointer"], stdin=sp.PIPE, stdout=sp.PIPE)
            bench.receive(pointer, "ready")
            pointer.stdin.write(f"move {CENTER_X} {center(1)}\n".encode())
            start = int(bench.receive(pointer))

        next(row for row in panel.stderr if row.startswith(marker))
        return (bench.CLOCK() - start,)


def lock_sample(cache):
    with bench.session(cache=cache) as session, scenario_deadline(10, label="lock startup"):
        start = bench.CLOCK()
        screen = session.process([session.bench.with_name("lock")], stdout=sp.PIPE)
        next(row for row in screen.stdout if row == b"drawn\n")
        return (bench.CLOCK() - start,)


def cache_samples(results, label, stages, measure, count):
    with tempfile.TemporaryDirectory(prefix="wm-app-cache-") as directory:
        cache = Path(directory)
        measure(cache)

        for mode, directory in (("Cold", None), ("Warm", cache)):
            for _ in range(count):
                for stage, duration in zip(stages, measure(directory), strict=True):
                    results.setdefault(f"{mode} {label} to {stage}", []).append(duration)


def cold_start(_count):
    """Time fresh compositor processes through their first headless frame."""
    samples = []

    for _ in range(STARTUP_SAMPLES):
        with bench.session(trace=True) as session:
            trace = events(session)
            first = next(stamp for stamp, name, _ in trace if name == "frame")
            samples.append(first - session.started_ns)

    return {"Cold first frame": samples}


def startup_timeline(count):
    """Split fresh process startup at socket readiness and the first client callback."""

    def sample(cache):
        with bench.session(trace=True, cache=cache) as session:
            callback(session)
            acknowledged = bench.CLOCK() - session.started_ns
            first = next(stamp for stamp, name, _ in events(session) if name == "frame")
            return session.startup_ns, first - session.started_ns, acknowledged

    results = {}
    stages = ("socket ready", "first compositor frame", "first client callback")
    cache_samples(results, "startup", stages, sample, count)

    return results


def app_startup(count):
    results = {}
    stages = ("Wayland connect", "first commit", "first map", "first compositor frame")

    for label, command, role in APPLICATIONS:
        cache_samples(results, label, stages, lambda cache: sample(command, role, cache), count)

    stages = ("X11 connect", "X11 MapRequest", "first map", "first compositor frame")
    cache_samples(results, "XWayland", stages, xwayland_sample, count)
    cache_samples(results, "panel tooltip", ("first client callback",), panel_sample, count)
    cache_samples(results, "lock screen", ("first draw acknowledgment",), lock_sample, count)

    return results


def panel_startup(count):
    results = {}
    stage = ("first client callback",)
    cache_samples(
        results, "panel calendar", stage, lambda cache: panel_sample(cache, "Super+n"), count
    )
    cache_samples(
        results,
        "panel dashboard",
        stage,
        lambda cache: panel_sample(cache, "Super+s", b"drawer-glass"),
        count,
    )

    return results


def startup_workloads():
    from bench_startup_desktop import desktop_startup

    return (cold_start, startup_timeline, desktop_startup, app_startup, panel_startup)
