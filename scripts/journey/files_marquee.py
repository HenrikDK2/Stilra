"""Verify Files rectangle selection with pointer input and visible pixels."""

import re
from pathlib import Path

from files_drag_trash import LIST_SOFT, open_path
from files_fixture import FOLDER_RGB
from visuals import deadline


ACCENT = (18, 102, 170)


def capture_marquee(desktop, shot, view, bounds):
    if Path("/workspace/.target").is_dir():
        renderer = desktop.env["STILRA_HEADLESS_RENDERER"]
        path = Path("/workspace/.target") / f"marquee-{renderer}-{view}.ppm"
        path.write_bytes(shot.crop(*bounds).ppm())


def inspect_marquee(desktop, listed):
    folder = desktop.home / ".marquee"
    folder.mkdir()

    for name in ("01", "02", "03"):
        (folder / name).mkdir()

    open_path(desktop, folder, listed)

    def rows(frame):
        return tuple(LIST_SOFT * 12 in frame.crop(930, y, 16, 5).data for y in (112, 160, 207))

    desktop.step("drag from blank Details space across two rows")
    blank = desktop.until_frame(lambda frame: rows(frame) == (False, False, False))

    with deadline("Details marquee did not select both intersected rows"):
        shot = desktop.until_frame(
            lambda frame: (
                rows(frame) == (False, True, True)
                and frame.pixel(810, 260) != blank.pixel(810, 260)
            ),
            trigger=lambda: desktop.pointer("move 900 280", "button left down", "move 750 150"),
        )

    details_crop = (310, 90, 650, 210)
    capture_marquee(desktop, shot, "details", details_crop)

    desktop.pointer("button left up", "move 120 380")

    with deadline("Details rectangle remained after release"):
        desktop.until_frame(
            lambda frame: (
                rows(frame) == (False, True, True)
                and frame.pixel(810, 260) == blank.pixel(810, 260)
            )
        )

    desktop.step("cancel a Ctrl drag and keep the original Details selection")
    desktop.pointer(
        "modifiers 4", "move 900 280", "button left down", "move 750 150", "modifiers 0"
    )

    with deadline("Ctrl drag did not toggle the original selection"):
        desktop.until_frame(lambda frame: rows(frame) == (False, False, False))

    desktop.key("Escape")
    desktop.pointer("button left up")

    with deadline("Escape did not restore the two selected rows"):
        canceled = desktop.until_frame(lambda frame: rows(frame) == (False, True, True))

    capture_marquee(desktop, canceled, "canceled", details_crop)

    desktop.step("add two rows with Shift and release in the sidebar")
    desktop.pointer("move 750 112", "button left down", "button left up")
    desktop.until_frame(lambda frame: rows(frame) == (True, False, False))
    desktop.pointer(
        "modifiers 1",
        "move 900 280",
        "button left down",
        "move 120 150",
        "button left up",
        "modifiers 0",
    )

    with deadline("Shift drag did not commit the three selected rows"):
        desktop.until_frame(lambda frame: rows(frame) == (True, True, True))

    desktop.key("Ctrl+2", "Escape")
    inspect_grid_marquee(desktop)
    desktop.key("Ctrl+1")
    desktop.key("Alt+Home")
    listed(desktop.home)


def inspect_grid_marquee(desktop):
    desktop.step("drag from a Grid gutter across the first two tiles")
    art = re.compile(b"(?:" + re.escape(bytes(FOLDER_RGB)) + b"){55,}")

    def centers(frame):
        return [(run.start() + run.end()) // 6 for run in art.finditer(frame.row(115))]

    with deadline("Grid did not draw the three folder icons"):
        shot = desktop.until_frame(lambda frame: len(centers(frame)) == 3)

    first, second, third = centers(shot)
    gutter = (second + third) // 2
    bounds = (first - 65, 75, third - first + 130, 185)
    accent = bytes(ACCENT) * 12

    def pills(frame):
        return tuple(accent in frame.crop(x - 25, 165, 50, 75).data for x in (first, second, third))

    desktop.pointer(f"move {gutter} 220", "button left down", f"move {first} 100")

    with deadline("Grid did not draw the rectangle from the gutter"):
        frame = desktop.until_frame(
            lambda frame: frame.pixel(first + 20, 214) != shot.pixel(first + 20, 214)
        )

    capture_marquee(desktop, frame, "grid", bounds)
    desktop.pointer("button left up", "move 120 380")

    with deadline("Grid did not select the two intersected tiles"):
        desktop.until_frame(lambda frame: pills(frame) == (True, True, False))
