"""Real Files drags and app artwork for the dock journey."""

import os
import re
import select
import subprocess
import time
from contextlib import contextmanager

from apps import application
from directory_events import MOVED_TO, DirectoryEvents
from files_fixture import fixture_png
from visuals import config_edit, deadline, first_map


MARK = (142, 149, 163)
INSERT = (80, 156)
TERMINAL_COLORS = ((119, 90, 187), (32, 24, 51), (238, 221, 255))


def order(config):
    return re.search(r"(?m)^\s*dock\s*=\s*(.+)$", config.read_text())[1].split()


def drop(desktop, config, *, source=None):
    def without_dock(path):
        return re.sub(r"(?m)^[ \t]*dock[ \t]*=.*$", "", path.read_text())

    before = without_dock(source or config)

    with (
        deadline("dock did not persist the drop"),
        DirectoryEvents(config.parent, MOVED_TO) as events,
    ):
        desktop.pointer("button left up")
        next(name for name in events.names() if name == os.fsencode(config.name))

    assert without_dock(config) == before, "pin write changed other config settings"

    return order(config)


@contextmanager
def panel_stopped(desktop):
    log = desktop.log.with_name("panel.log")
    startup = re.findall(r"\bpid=(\d+) .*msg=panel configuration", log.read_text())
    fd = os.pidfd_open(int(startup[-1]))

    try:
        with config_edit(
            desktop, lambda text: text.replace("\npanel {", "\npanel {\n enabled = no", 1)
        ):
            with deadline("panel did not stop"):
                assert select.select([fd], [], [], 5)[0], "panel did not stop"

            yield
            restarted = time.monotonic_ns()

        with deadline("panel did not restart with the saved pins"):
            first_map(desktop, rb'namespace="panel"', restarted)
    finally:
        os.close(fd)


@contextmanager
def system_panel(desktop, source, xdg):
    # Give the real panel a fresh XDG config without disturbing the compositor's config watcher.
    command = [
        "env",
        f"STILRA_DEFAULT_CONFIG={source}",
        f"XDG_CONFIG_HOME={xdg}",
        "panel",
        "--config",
        source,
    ]
    started = time.monotonic_ns()

    with application(desktop, command):
        with deadline("panel did not map with the installed config path"):
            first_map(desktop, rb'namespace="panel"', started)

        yield


def marker(frame):
    run = bytes(MARK) * 12
    return next((y for y in range(99, 450) if run in frame.row(y)[: 62 * 3]), None)


def pin_badge(frame, icon_top):
    accent = (245, 165, 36)
    return any(
        frame.pixel(x, y) == accent
        for y in range(icon_top + 20, icon_top + 40)
        for x in range(45, 61)
    )


def drag(desktop, point, target, *, requests=None):
    x, y = point
    crossing = (x, y + 15) if x < INSERT[0] else (x + 45, y + 3)
    desktop.pointer(f"move {x} {y}", "button left down", f"move {crossing[0]} {crossing[1]}")

    if requests is not None:
        with deadline("Files did not start a drag"):
            next(line for line in requests if b".start_drag(" in line)

    desktop.pointer(f"move {target[0]} {target[1]}")


def drag_from_files(desktop, folder, interaction):
    started = time.monotonic_ns()

    argv = ["env", "WM_FILES_TRACE=1", "WAYLAND_DEBUG=client", "files", folder]

    with application(desktop, argv, stderr=subprocess.PIPE) as process:
        first_map(desktop, rb'app_id=Some\("files"\)', started)

        with deadline("Files did not render the drag source"):
            path = b'path="' + os.fsencode(folder) + b'"'
            assert any(
                line.startswith(b"files-listed n=1 ") and path in line for line in process.stderr
            )
            assert any(line.startswith(b"files-presented") for line in process.stderr)

        interaction(process.stderr)


def terminal_art():
    rim, screen, prompt = map(bytes, TERMINAL_COLORS)
    rows = []

    for y in range(24):
        arrow = 6 + min(y - 8, 16 - y)
        row = bytearray()

        for x in range(24):
            in_screen = 2 <= x < 22 and 4 <= y < 21
            in_prompt = (8 <= y <= 16 and arrow <= x < arrow + 2) or (
                16 <= y <= 17 and 13 <= x < 19
            )
            row.extend(prompt if in_prompt else screen if in_screen else rim)

        rows.append(bytes(row))

    return fixture_png(pixels=rows)


def calendar_art():
    rim = bytes(MARK)
    sheet = bytes((236, 238, 242))
    ink = bytes((54, 62, 68))
    rows = []

    for y in range(24):
        if y < 5 or y >= 22:
            rows.append(rim * 24)
        else:
            marks = ink if y in (10, 11, 15, 16, 19, 20) else sheet
            rows.append(rim * 2 + sheet * 3 + (marks * 2 + sheet * 3) * 3 + sheet * 2 + rim * 2)

    return fixture_png(pixels=rows)
