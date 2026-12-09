"""Hold a real foot launch before map and watch the dock pixels settle."""

import os
import re
import select
import shlex
import shutil
import socket
import sys
import time
from contextlib import closing
from pathlib import Path

if __name__ != "__main__":
    from captures import capture, from_physical
    from directory_events import MOVED_TO, DirectoryEvents
    from files_cases import appearance, click
    from files_fixture import APPIMAGE_RGB, fixture_appimages, fixture_png
    from frame_pixels import Frame
    from launch_survival import launched_foot
    from panel_sections import check_button_feedback
    from session_io import recorded_frames
    from shell_cases import changed
    from visuals import TIMEOUT_SCALE, config_edit, deadline, first_map


FOOT = (22, 119)
NO_WINDOW = (22, 174)
FOOT_FILL = (19, 119, 1, 1)
NO_WINDOW_FILL = (19, 174, 1, 1)
RUNNING = (1, 108, 4, 22)
FOOT_ICON_RGB = (235, 21, 161)
DOCK_CROP = (6, 90, 72, 112)


def hovered(desktop, point, region):
    previous = appearance(desktop, region)
    frame = desktop.until_frame(
        lambda shot: shot.crop(*region).max_difference(previous) > 4,
        trigger=lambda: desktop.pointer(f"move {point[0]} {point[1]}"),
    )

    return frame.crop(*region)


def no_idle_tooltip(desktop):
    """An app that is not running has nothing to say: hovering it opens no tooltip."""
    desktop.step("hover an app that is not running past the tooltip delay and see no tooltip")
    beside = (80, NO_WINDOW[1] - 30, 220, 60)
    before = appearance(desktop, beside)
    time.sleep(1.5 * TIMEOUT_SCALE)
    assert appearance(desktop, beside).max_difference(before) <= 4, "idle dock app showed a tooltip"


def pulse(desktop, point, region, baseline):
    first = desktop.until_frame(
        lambda shot: shot.crop(*region).max_difference(baseline) > 8,
        trigger=lambda: click(desktop, *point),
    ).crop(*region)
    desktop.region(
        region,
        lambda crop: crop.max_difference(baseline) > 8 and crop.max_difference(first) > 5,
    )


def review_frame(desktop, phase, shot):
    capture(shot, f"dock-launch-{phase}", crop=from_physical(DOCK_CROP))


def icon_edges(shot):
    rows = [row for row in range(94, 146) if shot.pixel(41, row) == FOOT_ICON_RGB]

    if rows:
        return rows[0], rows[-1]

    return None


def foot_pulse(desktop, gate, rest):
    review_frame(desktop, "rest", rest)
    rest_top, rest_bottom = icon_edges(rest)
    corner = (18, 96)
    exterior = (14, 119)
    red, _, blue = rest.pixel(*FOOT_FILL[:2])
    neutral = red - blue

    def raised(shot):
        red, _, blue = shot.pixel(*FOOT_FILL[:2])
        edges = icon_edges(shot)

        if edges is None or red - blue - neutral < 8:
            return False

        top, bottom = edges
        lifted = 2 <= rest_top - top <= 5 and 2 <= rest_bottom - bottom <= 5

        if lifted:
            assert shot.pixel(*corner) == rest.pixel(*corner), "launch tinted the rounded corner"
            assert shot.pixel(*exterior) == rest.pixel(*exterior), "launch tinted outside the tile"

        return lifted

    # Subscribe before the click and hold the launched client at its map gate
    # until a recorded frame shows the tint and lift together.
    with closing(recorded_frames(desktop.frames)) as events:
        click(desktop, *FOOT)

        with deadline("foot did not reach its map gate"):
            child, _ = gate.accept()

        with child:
            desktop.pointer("move 320 400")
            shot = next(frame for frame in map(Frame.parse, events) if raised(frame))
            review_frame(desktop, "pulse", shot)
            child.sendall(b"1")


def running_mark(shot):
    x, y, width, height = RUNNING
    return any(
        max(abs(a - b) for a, b in zip(shot.pixel(column, row), shot.pixel(x + width + 3, row)))
        > 25
        for column in range(x, x + width)
        for row in range(y, y + height)
    )


def dock_launch(desktop):
    entries = Path(desktop.env["XDG_DATA_HOME"]) / "applications"
    gate_path = desktop.home / "foot-launch.sock"
    command = shlex.join([sys.executable, str(Path(__file__).resolve()), str(gate_path)])
    icon = desktop.home / "foot-launch.png"
    icon.write_bytes(fixture_png(FOOT_ICON_RGB))
    foot = entries / "launch-pulse-foot.desktop"
    foot.write_text(
        f"[Desktop Entry]\nType=Application\nName=Journey foot\nExec={command}\n"
        f"Icon={icon}\nStartupWMClass=pulse-foot-window\n"
    )
    no_window = entries / "launch-pulse-no-window.desktop"
    no_window.write_text(
        "[Desktop Entry]\nType=Application\nName=No window\nExec=true\nIcon=system-run\n"
    )

    def pins(text):
        return re.sub(
            r"(?m)^(\s*dock\s*=).*$", r"\1 launch-pulse-foot launch-pulse-no-window", text
        )

    with socket.socket(socket.AF_UNIX) as gate:
        gate.bind(str(gate_path))
        gate.listen()
        desktop.pointer("move 320 400")

        with config_edit(desktop, pins):
            with deadline("foot dock tile did not load"):
                rest = desktop.until_frame(icon_edges)

            desktop.step("see the rounded foot tile breathe and its icon lift before map")

            with deadline("foot dock icon did not pulse before map"):
                foot_pulse(desktop, gate, rest)

            with deadline("foot did not map and settle to its running indicator"):
                desktop.mapped(rb'app_id=Some\("pulse-foot-window"\)')
                desktop.until_frame(running_mark)

            desktop.key("Super+d")

            with deadline("foot running indicator did not clear on close"):
                desktop.until_frame(lambda shot: not running_mark(shot))

            desktop.step("see a dock launch without a window pulse and time out")

            with deadline("no-window launch did not pulse and fade"):
                idle = hovered(desktop, NO_WINDOW, NO_WINDOW_FILL)
                no_idle_tooltip(desktop)
                pulse(desktop, NO_WINDOW, NO_WINDOW_FILL, idle)
                desktop.golden(NO_WINDOW_FILL, idle, tolerance=5)

            desktop.pointer("move 320 400")

    gate_path.unlink()
    icon.unlink()
    foot.unlink()
    no_window.unlink()


def keep_dock_app(desktop, dock_area, open_drawer):
    desktop.step("launch foot from the dock and keep Do Not Disturb after panel restart")
    panel_log = desktop.log.with_name("panel.log")
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra/config"
    startup = re.findall(r"\bpid=(\d+) .*msg=panel configuration", panel_log.read_text())
    fd = os.pidfd_open(int(startup[-1]))
    dock = appearance(desktop, dock_area)

    try:
        with config_edit(
            desktop, lambda config: config.replace("dock = files", "dock = journey-foot")
        ):
            changed(desktop, dock_area, dock)

            with launched_foot(desktop, "dock-launch-survivor", lambda: click(desktop, 50, 126)):
                switch = (485, 972, 44, 16)
                drawer = (96, 530, 365, 550)
                closed = appearance(desktop, drawer)
                open_drawer(desktop)
                changed(desktop, drawer, closed)
                expanded = appearance(desktop, switch)
                desktop.until_frame(
                    lambda frame: frame.crop(*switch).max_difference(expanded) > 20,
                    trigger=lambda: click(desktop, 271, 1035),
                )
                accent = bytes((245, 165, 36)) * 6
                check_button_feedback(desktop, (508, 981), (350, 981), switch)
                source = config.read_text()

                with DirectoryEvents(config.parent, MOVED_TO) as events:
                    click(desktop, 508, 981)
                    assert b"config" in events.names(timeout=5), "Panel did not save Do Not Disturb"

                saved = config.read_text()
                assert "do-not-disturb = yes" in saved
                assert all(line in saved for line in source.splitlines())
                desktop.key("Escape", "Escape")

                temporary = config.with_suffix(".journey")
                temporary.write_text(
                    saved.replace("dock = journey-foot", "dock = journey-foot\n enabled = no")
                )
                temporary.replace(config)
                assert select.select([fd], [], [], 5)[0], "Panel did not stop"
                temporary.write_text(saved)
                restarted = time.monotonic_ns()
                temporary.replace(config)

                with deadline("Panel did not restart"):
                    first_map(desktop, rb'namespace="panel"', restarted)

                closed = appearance(desktop, drawer)
                desktop.key("Super+s")
                opened = changed(desktop, drawer, closed)
                click(desktop, 271, 1035)
                changed(desktop, drawer, opened)
                desktop.region(switch, lambda crop: accent in crop.data)

                with DirectoryEvents(config.parent, MOVED_TO) as events:
                    click(desktop, 508, 981)
                    assert b"config" in events.names(timeout=5), "Panel did not save new state"

                assert "do-not-disturb = no" in config.read_text(), "Panel did not restore DND"
                desktop.key("Escape", "Escape")
    finally:
        os.close(fd)


def appimage_launch(desktop):
    desktop.step("run an AppImage from Files and see its embedded icon pulse before map")
    flow = Path(shutil.which("wm", path=desktop.env["PATH"])).parent / "examples/flow-client"
    image = fixture_appimages(desktop.home / "launch-appimage", executable=flow)
    pixels = bytes(APPIMAGE_RGB) * 12
    tile = (19, 151, 46, 46)

    def thumbnail(shot):
        for y in range(80, 260):
            x = shot.row(y).find(pixels, 83 * 3)

            if x >= 0:
                return (x // 3 + 6, y + 3)

        return None

    with socket.socket(socket.AF_UNIX) as gate:
        gate.bind(str(desktop.home / "appimage-map.sock"))
        gate.listen()

        with desktop.launch(["files", image.parent], rb'app_id=Some\("files"\)'):
            with deadline("Files did not start the AppImage"):
                shot = desktop.until_frame(thumbnail)
                click(desktop, *thumbnail(shot))
                desktop.key("Return")
                child, _ = gate.accept()

            with child:
                with deadline("embedded AppImage artwork did not pulse before map"):

                    def has_artwork(shot):
                        return pixels in shot.crop(*tile).data

                    first = desktop.until_frame(has_artwork).crop(*NO_WINDOW_FILL)
                    desktop.until_frame(
                        lambda shot: (
                            has_artwork(shot)
                            and shot.crop(*NO_WINDOW_FILL).max_difference(first) > 8
                        )
                    )

                child.sendall(b"1")

            with deadline("AppImage did not map when released"):
                desktop.mapped(rb"Embedded\.AppImage")
                desktop.key("Super+d")


if __name__ == "__main__":
    with socket.socket(socket.AF_UNIX) as gate:
        gate.connect(sys.argv[1])

        if gate.recv(1) != b"1":
            sys.exit(0)

    os.execlp("foot", "foot", "--app-id=pulse-foot-window")
