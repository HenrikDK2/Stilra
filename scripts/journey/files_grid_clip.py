"""A selected grid tile's full file name sits whole inside its caption pill, never clipped."""

from captures import capture, scale
from files_drag_trash import FOCUS
from files_fixture import fixture_theme
from files_launch import file_window
from visuals import deadline

PILL = bytes.fromhex("2b527d")
NAMES = (
    "stilra-profile-20261209T181539-c5gh5y.zip",
    "zstilra-profile-20261209T181539-c5gh5y.zip",
)


def pill_box(frame, rect):
    """Rows and columns painted in the pill colour."""
    shot = frame.crop(*rect)
    rows, columns = [], []

    for y in range(shot.height):
        pixels = shot.row(y)
        hits = [x // 3 for x in range(0, len(pixels), 3) if pixels[x : x + 3] == PILL]

        if len(hits) >= 4:
            rows.append(y)
            columns += hits

    return rows, columns


def check_whole(frame, rect, label):
    """Every glyph row and column lies inside the pill; no text hangs below it."""
    pill_rows, pill_columns = pill_box(frame, rect)
    assert pill_rows, (label, "no pill")
    # Neighbouring captions and icons share these rows, so judge only the pill's own columns.
    left, right = min(pill_columns), max(pill_columns)
    shot = frame.crop(*rect)
    inside = []

    for y in range(pill_rows[0], pill_rows[-1] + 1):
        row = shot.row(y)

        if any(min(row[3 * x : 3 * x + 3]) >= 200 for x in range(left, right + 1)):
            inside.append(y)
            edge = [
                x
                for x in (*range(left, left + 3), *range(right - 2, right + 1))
                if min(row[3 * x : 3 * x + 3]) >= 200
            ]
            assert not edge, (label, "glyphs touch the pill sides", y, edge)

    assert inside, (label, "no ink in pill")
    lines = 1 + sum(b - a > 3 for a, b in zip(inside, inside[1:]))
    assert lines >= 3, (label, "name did not wrap to 3 lines", lines)
    gap = pill_rows[-1] - inside[-1]
    assert gap >= 2, (label, "last line reaches the pill bottom", gap)


def exercise(desktop):
    folder = desktop.home / "Zips"
    folder.mkdir()

    for name in NAMES:
        (folder / name).write_bytes(b"x")

    for number in range(30):
        (folder / f"t-{number:02}.txt").write_bytes(b"x")

    config = desktop.home / "files-grid-clip.conf"
    config.write_text("files {\n}\nanimations = off\n" + fixture_theme(FOCUS))
    env = dict(desktop.env, WM_FILES_TRACE="1")
    env.pop("WM_TEST_ANIMATIONS", None)
    area = tuple(round(value * scale()) for value in (230, 60, 600, 840))

    with file_window(desktop, folder, env, config) as (process, trace, listed):
        desktop.step("select the long-named zip in the grid, first and last row")
        desktop.key("Ctrl+2", "Ctrl+0", "Escape")

        floor = 0

        for key, label in (("Home", "first"), ("End", "last")):
            desktop.key(key)

            def shown(frame):
                rows = pill_box(frame, area)[0]

                # The pill of the new selection, below the previous one.
                return len(rows) >= round(40 * scale()) and rows[0] > floor

            with deadline(f"the {label} tile did not show its pill"):
                frame = desktop.until_frame(shown)

            floor = pill_box(frame, area)[0][0] + round(40 * scale())

            capture(frame, f"clip-{label}", crop=tuple(v / scale() for v in area))
            check_whole(frame, area, label)
