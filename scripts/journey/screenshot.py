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
def exported(folder, expected=None, *, expected_bytes=None, different_from=None):
    folder.mkdir(parents=True, exist_ok=True)

    with DirectoryEvents(folder, MOVED_TO) as events:
        yield
        path = folder / os.fsdecode(next(name for name in events.names() if name.endswith(b".png")))

    png = path.read_bytes()
    size = dimensions(png)
    assert expected is None or size == expected, size
    assert expected_bytes is None or png == expected_bytes, "clipboard PNG differs from saved PNG"
    assert different_from is None or png != different_from, "cursor missing from fresh screenshot"
    assert path.stat().st_mode & 0o777 == 0o600
    path.unlink()


@contextmanager
def editor(desktop, *, check_live=False, ready=True):
    with ExitStack() as stack:
        prior = desktop.log.read_bytes().count(b"\n")
        rows = islice(log_lines(desktop.log, stack), prior, None)
        modes = (834, 1010, 130, 23)

        if desktop.shot:
            modes = desktop.shot.rect(modes)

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

        if not ready:
            pass
        elif frames is None:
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


def capture_region(desktop):
    drag(desktop, 230, 230, 690, 480)
    desktop.until_frame(lambda frame: frame.pixel(400, 390) == (34, 96, 142))
    crop_for_review(desktop, "selection", (195, 190, 540, 330))
    crop_for_review(desktop, "selection-toolbar", (786, 980, 355, 84))
    click(desktop, 1064, 1022)
    desktop.region((604, 1010, 28, 24), lambda frame: max(frame.data) > 160)


def first_drags(desktop, folder, size):
    desktop.step("send first press and drag immediately after each screenshot map")

    for _ in range(8):
        desktop.pointer("move 230 230")

        with editor(desktop, ready=False), exported(folder, size):
            desktop.pointer("button left down", "move 690 480", "button left up")
            desktop.key("Ctrl+s")

    desktop.step("screenshot hover works on map under a stationary pointer")
    label = (831, 974, 74, 26)
    desktop.pointer("move 230 230")

    with editor(desktop):
        neutral = desktop.until_frame(lambda _: True).crop(*label)
        desktop.key("Escape")

    desktop.pointer("move 865 1022")

    with editor(desktop):
        desktop.region(label, lambda frame: frame.max_difference(neutral) > 32)
        desktop.key("Escape")


def crop_for_review(desktop, name, rect, predicate=None):
    destination = desktop.env.get("WM_PROFILE")

    if destination or predicate:
        frame = desktop.until_frame(predicate or (lambda _: True))

    if destination:
        from pathlib import Path

        crop = frame.crop(*rect)
        path = Path(destination) / f"screenshot-{name}.ppm"
        path.write_bytes(f"P6\n{crop.width} {crop.height}\n255\n".encode() + crop.data)


def annotations(desktop):
    toolbar = (555, 950, 815, 114)
    crop_for_review(desktop, "editor-rest", toolbar)
    click(desktop, 645, 1022)
    edge = (699, 270, 7, 170)
    outside = desktop.until_frame(lambda _: True).crop(*edge)
    drag(desktop, 689, 230, 713, 230)
    desktop.region(edge, lambda frame: frame.max_difference(outside) > 24)
    drag(desktop, 713, 230, 690, 230)
    desktop.golden(edge, outside)
    click(desktop, 605, 1022)
    tools = (
        ("arrow", 765),
        ("rectangle", 685),
        ("ellipse", 725),
        ("pen", 805),
        ("highlighter", 845),
        ("text", 886),
        ("blur", 926),
        ("pixelate", 966),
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
        click(desktop, tool_x, 1022)

        if index == 0:
            desktop.step("use annotation color and width controls")
            swatches = (696, 914, 164, 24)
            desktop.region(swatches, live_chip)
            crop_for_review(desktop, "editor-context", (555, 910, 815, 154))

            for swatch in (706, 733, 759, 786, 812, 838, 733):
                click(desktop, swatch, 926)

            click(desktop, 772, 965)
        elif tool in {"blur", "pixelate"}:
            click(desktop, tool_x + 16, 965)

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

        if index == 0:
            crop_for_review(desktop, "editor-selected", toolbar)

    desktop.step("undo and redo the last annotation")
    desktop.pointer("move 1027 1022")
    tip = (981, 960, 92, 40)
    crop_for_review(
        desktop, "editor-tooltip", toolbar, lambda frame: max(frame.crop(*tip).data) > 175
    )
    click(desktop, 1027, 1022)
    desktop.golden(area, old)
    click(desktop, 1067, 1022)
    desktop.golden(area, annotated)


def exercise_editor(desktop):
    folder = desktop.home / "Pictures/Screenshots"
    # Fractional-scale projection rounds the two drag edges separately.
    region_size = (460, 251)
    first_drags(desktop, folder, region_size)
    desktop.step("Print opens the editor without showing the LIVE chip")

    desktop.pointer("move 100 150")

    with editor(desktop, check_live=True):
        desktop.step("click Copy and close the screenshot surface")
        capture_region(desktop)
        click(desktop, 1157, 1022)

    desktop.step("paste the PNG after close and compare it with a saved copy")
    copied = desktop.run("wl-paste", "--type", "image/png")
    assert desktop.run("wl-paste", "--type", "image/png") == copied, "second paste differs"
    desktop.pointer("move 100 150")

    with editor(desktop):
        capture_region(desktop)

        desktop.step("click Save, verify PNG in configured folder, and close editor")

        with exported(folder, region_size, expected_bytes=copied):
            click(desktop, 1251, 1022)

    with editor(desktop):
        capture_region(desktop)

        with exported(folder, region_size, expected_bytes=copied):
            desktop.step("right-click Save and choose Save as from the menu")
            menu = (1260, 1031, 120, 25)
            idle = desktop.until_frame(lambda _: True).crop(*menu)
            desktop.pointer("move 1251 1022", "button right down", "button right up")
            desktop.region(menu, lambda frame: frame.max_difference(idle) > 24)
            click(desktop, 1315, 1045)
            desktop.key("Return")

    with editor(desktop):
        desktop.step("annotate a region, undo, redo, then close with Ctrl+C")
        capture_region(desktop)
        annotations(desktop)
        desktop.key("Ctrl+c")

    annotated = desktop.run("wl-paste", "--type", "image/png")
    assert dimensions(annotated) == region_size
    assert annotated != copied, "Ctrl+C did not replace the clipboard image"

    desktop.step("select a real window and save to its own folder")

    with desktop.launch(["files"], rb'app_id=Some\("files"\)'), editor(desktop):
        click(desktop, 865, 1022)
        click(desktop, 930, 390)
        path_row = (710, 380, 500, 35)
        idle = desktop.until_frame(lambda _: True).crop(*path_row)
        desktop.step("click the Save As chevron and verify the folder dialog opens")
        click(desktop, 1313, 1022)
        opened = desktop.region(path_row, lambda frame: frame.max_difference(idle) > 24)
        desktop.key("BackSpace")
        desktop.region(path_row, lambda frame: frame.max_difference(opened) > 24)

        with exported(folder.parent):
            desktop.key("Return")

    desktop.step("discard an output selection, then save an output with Shift+Print")
    prior = set(folder.parent.rglob("*.png"))

    with editor(desktop):
        click(desktop, 902, 1022)
        click(desktop, 950, 390)
        desktop.key("Escape")

    with exported(folder, (1920, 1080)):
        desktop.key("Shift+Print")

    assert set(folder.parent.rglob("*.png")) == prior

    desktop.step("choose a delay, include the cursor and change the save location")
    modes = (834, 1010, 130, 23)
    idle = desktop.until_frame(lambda _: True).crop(*modes)

    with editor(desktop):
        drag(desktop, 230, 230, 690, 480)
        desktop.until_frame(lambda frame: frame.pixel(400, 390) == (34, 96, 142))
        click(desktop, 969, 1022)
        options = (980, 878, 119, 108)
        initial = desktop.region(options, lambda frame: max(frame.data) > 140)
        click(desktop, 1070, 890)
        desktop.region(options, lambda frame: frame.max_difference(initial) > 40)
        click(desktop, 1020, 949)
        delay_value = (992, 880, 86, 20)
        desktop.region(delay_value, lambda frame: max(frame.crop(0, 0, 40, 20).data) > 125)
        cursor = (1052, 916, 41, 22)
        before = desktop.until_frame(lambda _: True).crop(*cursor)
        click(desktop, 1074, 926)
        desktop.region(cursor, lambda frame: frame.max_difference(before) > 40)
        click(desktop, 1074, 962)
        path_row = (710, 380, 500, 35)
        desktop.region(path_row, lambda frame: max(frame.data) > 128)
        desktop.key("BackSpace", "Return")

        desktop.step("click Capture, check that the overlay hides and save the PNG with cursor")
        click(desktop, 1064, 1022)
        desktop.pointer("move 455 400")
        desktop.golden(modes, idle)
        desktop.region((604, 1010, 28, 24), lambda frame: max(frame.data) > 160)

        with exported(folder.parent, region_size, different_from=copied):
            click(desktop, 1251, 1022)
