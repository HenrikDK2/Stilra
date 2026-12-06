"""Repeat a short desktop lifecycle while checking retained process resources."""

from bisect import bisect_right
from collections import Counter
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import time

from bench_deadline import scenario_deadline
from bench_drag import PointerClient
from bench_resources import ResourceWindow
import bench_session as bench
from bench_stats import pss
from session_io import log_lines

APPLICATIONS = (
    ("foot", ("foot", "/bin/sh")),
    ("zenity", ("zenity", "--text-info", "--editable", "--filename=/etc/os-release")),
    ("kdialog", ("kdialog", "--inputbox", "Churn")),
)
WARMUP_CYCLES = 3
MAX_CYCLES = 8
PSS_TOLERANCE_KIB = 3072


def resources(process):
    descriptors = {}

    for path in Path(f"/proc/{process.pid}/fd").iterdir():
        try:
            descriptors[path.name] = os.readlink(path)
        except FileNotFoundError:
            continue

    return descriptors, pss(process.pid)


def files_event(files, *parts):
    deadline = time.monotonic() + bench.TIMEOUT
    last_line = ""

    try:
        while True:
            line = bench.receive(files, timeout=max(0, deadline - time.monotonic()))

            if all(part in line for part in parts):
                return

            last_line = line
    except TimeoutError as error:
        raise TimeoutError(f"Files did not emit {parts!r}; last event: {last_line}") from error


def mapped(log, app):
    app_id = re.compile(rb'app_id=Some\("(?:[^"]*\.)?' + app.encode() + rb'"\)', re.I)
    line = next(line for line in log if b"first map" in line and app_id.search(line))

    return re.search(rb"client=Some\((InnerClientId \{[^}]+\})\)", line)[1]


def disconnected(log, identity):
    next(line for line in log if identity in line and b"msg=client disconnected" in line)


def reload_scale(config, log, scale):
    pending = config.with_suffix(".pending")
    pending.write_text(f"output {{\n scale = {scale}\n}}\n")
    pending.replace(config)
    event = next(line for line in log if b"configuration reload finished" in line)

    if b'result="ok"' not in event:
        raise RuntimeError(f"output reconfigure failed: {event.decode()}")


def screenshot(session, log):
    # grim uses the normal screencopy protocol. Wait for the full frame copy.
    command = session.process(["grim", "-t", "ppm", "/dev/null"])

    if command.wait(timeout=bench.TIMEOUT):
        raise RuntimeError("grim failed")

    disconnected(log, f"peer_pid=Some({command.pid})".encode())


def check_textures(trace, ends):
    events = [
        tuple(map(int, match))
        for match in re.findall(
            rb"^(\d+) vk-textures cached=(\d+) retired=(\d+)$",
            trace.read_bytes(),
            re.MULTILINE,
        )
    ]

    if not events:
        # Older binaries in an A/B run do not emit these diagnostic events.
        print("Churn Vulkan texture counts unavailable", file=sys.stderr)
        return

    stamps = [stamp for stamp, _, _ in events]
    samples = []

    for before, after in zip(ends, ends[1:]):
        index = bisect_right(stamps, after) - 1

        if index < 0 or stamps[index] <= before:
            raise RuntimeError("churn cycle did not submit a Vulkan frame")

        _, cached, retired = events[index]
        samples.append((cached, retired))

    print(f"Churn Vulkan textures (cached, retired): {samples}", file=sys.stderr)
    warm_cached, warm_retired = samples[WARMUP_CYCLES - 1]

    if any(
        cached > warm_cached or retired > warm_retired
        for cached, retired in samples[WARMUP_CYCLES:]
    ):
        raise RuntimeError("Vulkan retained textures after churn")


def cycle(session, log, files, pointer, home, folder, config, env):
    for app, command in APPLICATIONS:
        child = session.process(command, env=env)
        client = mapped(log, app)
        screenshot(session, log)

        if app == "kdialog":
            # Cover abrupt client disconnect as well as graceful toplevel close.
            child.terminate()
        else:
            session.send("Super+d")

        child.wait(timeout=bench.TIMEOUT)
        disconnected(log, b"client=" + client)

    session.send("Super+2")
    reload_scale(config, log, "1.25")
    screenshot(session, log)
    session.send("Super+1")
    reload_scale(config, log, "1")
    session.send("Home")
    session.send("Return")
    files_event(files, "files-listed ", f'path="{folder}"')
    session.send("Alt+Home")
    files_event(files, "files-listed ", f'path="{home}"')
    pointer.command("move 600 113")
    pointer.command("button right down")
    pointer.command("button right up")
    files_event(files, "files-menu-ready")
    session.send("Escape")
    files_event(files, "xdg_popup", ".destroy()")
    screenshot(session, log)


def churn(count):
    config = Path(os.environ["WM_BENCH_CONFIG"])
    vulkan = os.environ.get("WM_BENCH_RENDERER") == "vulkan"
    durations = []

    with (
        scenario_deadline(30, label="desktop churn"),
        bench.session(trace=vulkan, wallpaper=False) as session,
    ):
        home = session.path / "browse"
        folder = home / "A"
        folder.mkdir(parents=True)
        (folder / "file").touch()
        env = session.env | {
            "HOME": str(home),
            "GDK_BACKEND": "wayland",
            "QT_QPA_PLATFORM": "wayland",
        }
        files = session.process(
            [session.bench.with_name("files"), "--config", config, home],
            env=env | {"WM_FILES_TRACE": "1", "WAYLAND_DEBUG": "client"},
            stdout=sp.PIPE,
            stderr=sp.STDOUT,
        )
        log = log_lines(Path(session.env["XDG_STATE_HOME"]) / "stilra/logs/wm.log", session.stack)
        mapped(log, "files")
        files_event(files, "files-listed ", f'path="{home}"')
        pointer = PointerClient(session)
        processes = (session.wm, files)
        samples = []
        ends = [bench.CLOCK()]
        files_window = ResourceWindow()

        for index in range(WARMUP_CYCLES + min(count, MAX_CYCLES)):
            before = bench.CLOCK()
            cycle(session, log, files, pointer, home, folder, config, env)
            ends.append(bench.CLOCK())

            if index >= WARMUP_CYCLES:
                durations.append(ends[-1] - before)

            samples.append([resources(process) for process in processes])

            if index == WARMUP_CYCLES - 1:
                first_wm = samples[0][0][0]
                warm_wm = samples[-1][0][0]
                added = sorted(warm_wm.items() - first_wm.items())
                removed = sorted(first_wm.items() - warm_wm.items())
                print(f"Churn wm warmup: added={added}, removed={removed}", file=sys.stderr)
                bench.resource_observer.get()(session.wm.pid, "start")
                files_window.observe(files.pid, "start")

        files_window.observe(files.pid, "end")
        session.finish()
        log.close()

        if vulkan:
            check_textures(session.path / "trace", ends)

    for name, usage in zip(("wm", "Files"), zip(*samples)):
        identities, memory = zip(*usage)
        descriptors = tuple(map(len, identities))
        print(f"Churn {name}: fd={descriptors}, PSS KiB={memory}", file=sys.stderr)
        targets = Counter(re.sub(r":\[\d+\]$", "", target) for target in identities[0].values())
        targets_by_name = dict(sorted(targets.items()))
        print(f"Churn {name}: first-cycle FD targets={targets_by_name}", file=sys.stderr)
        added = sorted(identities[-1].items() - identities[0].items())
        removed = sorted(identities[0].items() - identities[-1].items())
        print(f"Churn {name}: descriptors added={added}, removed={removed}", file=sys.stderr)
        fd_baseline = max(descriptors[:WARMUP_CYCLES])
        pss_baseline = max(memory[:WARMUP_CYCLES])

        if max(descriptors) > fd_baseline or max(memory) > pss_baseline + PSS_TOLERANCE_KIB:
            raise RuntimeError(f"{name} retained resources after churn")

    print(
        f"Churn Files: {files_window.metrics['cpu_ms_per_s']:.3f} CPU ms/s, "
        f"{files_window.metrics['wakeups_per_s']:.3f} wakeups/s",
        file=sys.stderr,
    )

    return {"Desktop churn cycle": durations}
