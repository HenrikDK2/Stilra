"""Drive the standalone screenshot editor with the private desktop's input."""

import os
import re
import struct
from contextlib import ExitStack, closing, contextmanager
from itertools import islice

from directory_events import MOVED_TO, DirectoryEvents
from frame_pixels import Frame
from session_io import log_lines, recorded_frames


def live_chip(rail):
    return bytes((242, 85, 90)) * 4 in rail.data


def click(desktop, x, y):
    desktop.pointer(f"move {x} {y}", "button left down", "button left up")


def drag(desktop, x, y, end_x, end_y):
    desktop.pointer(f"move {x} {y}", "button left down", f"move {end_x} {end_y}", "button left up")


def dimensions(png):
    assert png[:16] == b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"

    return struct.unpack_from(">II", png, 16)


@contextmanager
def exported(folder, expected=None, *, expected_bytes=None):
    folder.mkdir(parents=True, exist_ok=True)

    with DirectoryEvents(folder, MOVED_TO) as events:
        yield
        path = folder / os.fsdecode(next(name for name in events.names() if name.endswith(b".png")))

    png = path.read_bytes()
    size = dimensions(png)
    assert expected is None or size == expected, size
    assert expected_bytes is None or png == expected_bytes, "clipboard PNG differs from saved PNG"
    assert path.stat().st_mode & 0o777 == 0o600
    path.unlink()


@contextmanager
def editor(desktop, *, check_live=False):
    with ExitStack() as stack:
        prior = desktop.log.read_bytes().count(b"\n")
        rows = islice(log_lines(desktop.log, stack), prior, None)
        modes = (880, 22, 210, 20)
        idle = desktop.until_frame(lambda _: True).crop(*modes)
        frames = (
            stack.enter_context(closing(recorded_frames(desktop.frames))) if check_live else None
        )
        desktop.key("Print")

        for row in rows:
            if b"msg=first map" not in row:
                continue

            assert b'namespace="wm-share"' not in row, row

            if b'namespace="screenshot"' in row:
                client = re.search(rb"InnerClientId \{[^}]+\}", row)[0]
                break

        if frames is None:
            desktop.region(modes, lambda frame: frame.max_difference(idle) > 24)
        else:
            for frame in map(Frame.parse, frames):
                assert not live_chip(frame.crop(3, 520, 70, 260)), "Print showed the LIVE chip"

                if frame.crop(*modes).max_difference(idle) > 24:
                    break

        yield

        for row in rows:
            assert b'namespace="wm-share"' not in row or b"msg=first map" not in row, row

            if client in row and b"msg=client disconnected" in row:
                break


def annotations(desktop):
    # The toolbar sits below the region, anchored to its left edge.
    tools = (
        ("arrow", 338),
        ("rectangle", 408),
        ("ellipse", 480),
        ("pen", 547),
        ("highlighter", 625),
        ("text", 706),
        ("blur", 767),
        ("pixelate", 837),
    )

    for index, (tool, tool_x) in enumerate(tools):
        desktop.step(f"draw a screenshot {tool}")
        x = 265 + (index % 4) * 100
        y = 266 + (index // 4) * 80

        # Blur and pixelate cross earlier marks on the solid wallpaper.
        if index >= 6:
            x, y = 265 + (index - 6) * 100, 265

        area = (x, y, 65, 40)
        old = desktop.until_frame(lambda _: True).crop(*area)
        click(desktop, tool_x, 504)

        if tool == "text":
            prompt = (780, 68, 208, 22)
            idle = desktop.until_frame(lambda _: True).crop(*prompt)
            click(desktop, x, y)
            opened = desktop.region(prompt, lambda frame: frame.max_difference(idle) > 24)
            desktop.text("Wrong")
            desktop.key("Shift+Home")
            desktop.text("Note")
            desktop.region(prompt, lambda frame: frame.max_difference(opened) > 24)
            desktop.key("Return")
        else:
            drag(desktop, x, y, x + 72, y + 53)

        annotated = desktop.region(area, lambda frame: frame.max_difference(old) > 16)

    desktop.step("undo and redo the last annotation")
    desktop.key("Ctrl+z")
    desktop.golden(area, old)
    desktop.key("Ctrl+Shift+z")
    desktop.golden(area, annotated)


def exercise_editor(desktop):
    folder = desktop.home / "Pictures/Screenshots"
    # Fractional-scale projection rounds the two drag edges separately.
    region_size = (460, 251)
    desktop.step("Print opens the editor without showing the LIVE chip")

    desktop.pointer("move 100 150")

    with editor(desktop, check_live=True):
        desktop.step("click Copy and close the screenshot surface")
        drag(desktop, 230, 230, 690, 480)
        desktop.until_frame(lambda frame: frame.pixel(400, 390) == (34, 96, 142))
        click(desktop, 1232, 512)

    desktop.step("paste the PNG after close and compare it with a saved copy")
    copied = desktop.run("wl-paste", "--type", "image/png")
    desktop.pointer("move 100 150")

    with editor(desktop):
        drag(desktop, 230, 230, 690, 480)
        desktop.until_frame(lambda frame: frame.pixel(400, 390) == (34, 96, 142))

        with exported(folder, region_size, expected_bytes=copied):
            desktop.step("right-click Save and choose Save as from the menu")
            menu = (1306, 525, 140, 27)
            idle = desktop.until_frame(lambda _: True).crop(*menu)
            desktop.pointer("move 1300 512", "button right down", "button right up")
            desktop.region(menu, lambda frame: frame.max_difference(idle) > 24)
            click(desktop, 1340, 539)
            desktop.key("Return")

    with editor(desktop):
        desktop.step("annotate a region, undo, redo, then close with Ctrl+C")
        drag(desktop, 230, 230, 690, 480)
        desktop.until_frame(lambda frame: frame.pixel(400, 390) == (34, 96, 142))
        annotations(desktop)
        desktop.key("Ctrl+c")

    annotated = desktop.run("wl-paste", "--type", "image/png")
    assert dimensions(annotated) == region_size
    assert annotated != copied, "Ctrl+C did not replace the clipboard image"

    desktop.step("select a real window and save to its own folder")

    with desktop.launch(["files"], rb'app_id=Some\("files"\)'), editor(desktop):
        click(desktop, 959, 32)
        click(desktop, 930, 390)
        path_row = (710, 380, 500, 35)
        idle = desktop.until_frame(lambda _: True).crop(*path_row)
        desktop.key("Ctrl+Shift+s")
        opened = desktop.region(path_row, lambda frame: frame.max_difference(idle) > 24)
        desktop.key("BackSpace")
        desktop.region(path_row, lambda frame: frame.max_difference(opened) > 24)

        with exported(folder.parent):
            desktop.key("Return")

    desktop.step("discard an output selection, then save an output with Shift+Print")
    prior = set(folder.parent.rglob("*.png"))

    with editor(desktop):
        click(desktop, 1045, 32)
        click(desktop, 950, 390)
        desktop.key("Escape")

    with exported(folder, (1920, 1080)):
        desktop.key("Shift+Print")

    assert set(folder.parent.rglob("*.png")) == prior
