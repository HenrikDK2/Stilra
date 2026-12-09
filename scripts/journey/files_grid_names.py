"""Grid captions: the focused tile shows its whole name; renaming edits that wrapped text."""

import time

from captures import capture, scale
from files_drag_trash import FOCUS
from visuals import deadline

BASE = 1.15
PILL = bytes.fromhex("2b527d")
# The accent: a selection highlight in the rename editor, never part of the quiet caption pill.
ACCENT = (18, 102, 170)
# A highlight is a long run of that colour; glyph strokes at any scale stay far shorter.
RUN = 24
LONG = "Bloodborne-Linux-x86_64.AppImage"
RENAMED = "Renamed-Bloodborne-Linux-x86_64-extra"


def pill_rows(frame, rect):
    """Rows of the caption pill, which no other element of the fixture folder draws."""
    shot = frame.crop(*rect)

    return [y for y in range(shot.height) if PILL * 4 in shot.row(y)]


def tally(frame, rect, rows):
    """Pixels of the unselected-name white and of dark on-accent ink inside the pill rows."""
    shot = frame.crop(*rect)
    white = dark = 0

    for y in rows:
        pixels = shot.row(y)

        for x in range(0, len(pixels), 3):
            pixel = tuple(pixels[x : x + 3])
            white += min(pixel) >= 225
            dark += max(pixel) <= 50

    return white, dark


def grid_names(desktop, env, config, file_window):
    factor = scale() / BASE
    # Logical area holding the first tile row and the row below it, at output scale.
    area = tuple(round(value * scale()) for value in (240, 60, 560, 330))
    line = round(17 * scale())
    folder = desktop.home / ".grid-names"
    folder.mkdir()
    (folder / LONG).write_bytes(b"x")

    for number in range(12):
        (folder / f"file-{number:02}.txt").write_bytes(b"x")

    with file_window(desktop, folder, env, config) as (process, _, _):
        desktop.step("show a long grid name in full when selected and edit it wrapped in place")

        with deadline("Files did not switch to Grid"):
            idle = desktop.until_frame(
                lambda frame: not pill_rows(frame, area),
                trigger=lambda: desktop.key("Ctrl+2", "Ctrl+0", "Escape"),
            )

        capture(idle, "grid-name-unselected", crop=tuple(v / scale() for v in area))

        with deadline("The focused tile did not show its whole name"):
            selected = desktop.until_frame(
                lambda frame: len(pill_rows(frame, area)) >= round(2.6 * line),
                trigger=lambda: desktop.key("Home"),
            )

        capture(selected, "grid-name-selected", crop=tuple(v / scale() for v in area))
        rows = pill_rows(selected, area)
        assert rows[-1] - rows[0] + 1 <= round(8 * line), "Caption pill is unbounded"
        white, dark = tally(selected, area, rows)
        assert white > 40 and dark == 0, ("Expanded name is not white", white, dark)
        assert bytes(ACCENT) * round(RUN * scale()) not in selected.crop(*area).data, (
            "Highlight without a selection"
        )

        with deadline("Rename did not open a borderless wrapped editor"):
            editing = desktop.until_frame(
                lambda frame: (
                    bytes(ACCENT) * round(RUN * scale()) in frame.crop(*area).data
                    and FOCUS * 16 not in frame.crop(*area).data
                ),
                trigger=lambda: desktop.key("F2"),
            )

        capture(editing, "grid-name-renaming", crop=tuple(v / scale() for v in area))
        white, _ = tally(editing, area, pill_rows(editing, area))
        assert white > 40, ("Rename text is not white", white)
        # The stem is selected on start: an accent highlight, far from the pill colour, carries it.
        assert bytes(ACCENT) * round(RUN * scale()) in editing.crop(*area).data, (
            "Selected stem is not highlighted"
        )
        before = len(pill_rows(editing, area))

        with deadline("The rename editor did not grow by a line while typing"):
            typed = desktop.until_frame(
                lambda frame: len(pill_rows(frame, area)) >= before + line // 2,
                trigger=lambda: desktop.text("Renamed-Bloodborne-Linux-x86_64-extra"),
            )

        assert FOCUS * 16 not in typed.crop(*area).data, "Rename drew a bordered input"
        desktop.key("Up", "Down", "Home", "End", "Shift+Home")
        desktop.key("End")
        desktop.key("Return")

        with deadline("The wrapped rename did not reach the disk"):
            target = folder / f"{RENAMED}.AppImage"
            stop = time.monotonic() + 10

            while not target.exists() and time.monotonic() < stop:
                time.sleep(0.1)

            assert target.exists() and not (folder / LONG).exists(), sorted(
                path.name for path in folder.iterdir()
            )

        # The view choice persists; leave Details so the capture tour starts from it.
        desktop.key("Ctrl+1")
        desktop.key("Ctrl+w")
        assert process.wait(timeout=5) == 0, factor
