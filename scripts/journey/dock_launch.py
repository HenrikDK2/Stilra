"""Hold a real foot launch before map and watch the dock pixels settle."""

import os
import re
import shlex
import shutil
import socket
import sys
from pathlib import Path

if __name__ != "__main__":
    from files_cases import appearance, click
    from files_fixture import APPIMAGE_RGB, fixture_appimages
    from visuals import config_edit, deadline


FOOT = (22, 119)
NO_WINDOW = (22, 174)
FOOT_FILL = (19, 119, 1, 1)
NO_WINDOW_FILL = (19, 174, 1, 1)
RUNNING = (1, 108, 4, 22)
FOOT_ICON = (31, 109, 19, 19)
DOCK_CROP = (6, 90, 72, 112)


def hovered(desktop, point, region):
    previous = appearance(desktop, region)
    frame = desktop.until_frame(
        lambda shot: shot.crop(*region).max_difference(previous) > 4,
        trigger=lambda: desktop.pointer(f"move {point[0]} {point[1]}"),
    )

    return frame.crop(*region)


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
    if folder := desktop.env.get("WM_PROFILE"):
        renderer = desktop.env["STILRA_HEADLESS_RENDERER"]
        path = Path(folder) / f"dock-launch-{renderer}-{phase}.ppm"
        path.write_bytes(shot.crop(*DOCK_CROP).ppm())


def foot_pulse(desktop):
    rest = desktop.until_frame(lambda _: True)
    review_frame(desktop, "rest", rest)
    destination = (34, 100, 15, 33)
    x, y, width, height = destination
    artwork = [
        (column, row)
        for column in range(x, x + width)
        for row in range(y + 5, y + height)
        if max(rest.pixel(column, row)) > 130
    ]
    assert artwork, "foot icon has no bright pixels to track"
    corner = (18, 96)
    exterior = (14, 119)
    red, _, blue = rest.pixel(*FOOT_FILL[:2])
    neutral = red - blue

    def raised(shot, minimum, maximum, offsets):
        red, _, blue = shot.pixel(*FOOT_FILL[:2])
        rise = red - blue - neutral

        if not minimum <= rise <= maximum:
            return False

        assert shot.pixel(*corner) == rest.pixel(*corner), "launch tinted the rounded corner"
        assert shot.pixel(*exterior) == rest.pixel(*exterior), "launch tinted outside the tile"
        stationary = sum(max(shot.pixel(x, y)) > 130 for x, y in artwork)

        return any(
            sum(max(shot.pixel(x, y - offset)) > 130 for x, y in artwork)
            > max(stationary, len(artwork) * 0.8)
            for offset in offsets
        )

    def launch():
        click(desktop, *FOOT)
        desktop.pointer("move 320 400")

    mid = desktop.until_frame(lambda shot: raised(shot, 11, 19, (2, 3, 4, 5)), trigger=launch)
    review_frame(desktop, "mid", mid)
    peak = desktop.until_frame(lambda shot: raised(shot, 20, 33, (4, 5)))
    review_frame(desktop, "peak", peak)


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
    foot = entries / "launch-pulse-foot.desktop"
    foot.write_text(
        f"[Desktop Entry]\nType=Application\nName=Journey foot\nExec={command}\n"
        "Icon=utilities-terminal\nStartupWMClass=pulse-foot-window\n"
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
        before = appearance(desktop, FOOT_ICON)

        with config_edit(desktop, pins):
            with deadline("foot dock tile did not load"):
                desktop.region(FOOT_ICON, lambda crop: crop.max_difference(before) > 20)

            desktop.step("see the rounded foot tile breathe and its icon lift before map")

            with deadline("foot dock icon did not pulse before map"):
                foot_pulse(desktop)

                with gate.accept()[0] as child:
                    child.sendall(b"1")

            with deadline("foot did not map and settle to its running indicator"):
                desktop.mapped(rb'app_id=Some\("pulse-foot-window"\)')
                desktop.until_frame(running_mark)

            desktop.key("Super+d")

            with deadline("foot running indicator did not clear on close"):
                desktop.until_frame(lambda shot: not running_mark(shot))

            desktop.step("see a dock launch without a window pulse and time out")

            with deadline("no-window launch did not pulse and fade"):
                idle = hovered(desktop, NO_WINDOW, NO_WINDOW_FILL)
                pulse(desktop, NO_WINDOW, NO_WINDOW_FILL, idle)
                desktop.golden(NO_WINDOW_FILL, idle, tolerance=5)

            desktop.pointer("move 320 400")

    gate_path.unlink()
    foot.unlink()
    no_window.unlink()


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
