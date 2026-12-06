"""Verify Files details rows and tiles through real input and frames."""

import re

from files_drag_trash import LIST_SOFT, click, open_path
from files_fixture import FOLDER_RGB
from shell_cases import changed
from visuals import deadline, field_caret


SELECTION = (43, 82, 125)
RULE = (113, 90, 139)
CARD = (73, 51, 102)
ACCENT = (18, 102, 170)


def inspect_menu(desktop, row, trace):
    desktop.step("see rounded menu rows, neutral hover and an adjacent Open With surface")
    x, y = row
    rect = (x, y, 560, 370)
    desktop.pointer("move 120 380")
    baseline = desktop.until_frame(details_selection).crop(*rect)
    click(desktop, x, y, "right")
    trace(b"files-menu-default app=journey-open")
    line = trace(b"files-menu-ready", b"child=false")
    width = round(int(line.split(b"width=")[1].split()[0]) * 1.15)
    card = desktop.region(rect, lambda area: area.pixel(22, 55) == CARD)
    assert card.pixel(0, 0) == baseline.pixel(0, 0)
    assert card.pixel(width + 4, 65) == baseline.pixel(width + 4, 65)
    desktop.pointer(f"move {x + 80} {y + 60}")
    hover = desktop.region(rect, lambda area: area.pixel(width - 28, 61) != CARD)
    assert hover.pixel(width - 28, 61) != ACCENT
    click(desktop, x + 80, y + 60)
    line = trace(b"files-menu-ready", b"child=true")
    height = round(int(line.split(b"height=")[1].split()[0]) * 1.15)
    assert height >= round((16 + 32 * 2 + 8) * 1.15)
    submenu = desktop.region(
        rect, lambda area: area.pixel(width + 18, 74) != baseline.pixel(width + 18, 74)
    )
    assert submenu.pixel(width + 9, 74) == CARD
    assert any(submenu.pixel(width + column, 74)[0] >= CARD[0] + 15 for column in range(4, 8))
    child_top = round(32 * 1.15)
    separator = child_top + height - round((12 + 32 + 5) * 1.15)

    for row in range(separator - 2, separator + 3):
        if submenu.pixel(width + 65, row)[0] >= CARD[0] + 25:
            assert submenu.pixel(width + 65, row) == submenu.pixel(width + 135, row)
            break
    else:
        raise AssertionError("Open With divider is missing")

    below = (width + 24, 35 + height + 12)
    assert submenu.pixel(*below) == baseline.pixel(*below)
    desktop.key("Escape", "Escape")
    desktop.pointer("move 120 380")
    clear = (x, y + 45, rect[2], rect[3] - 45)
    desktop.golden(clear, baseline.crop(0, 45, clear[2], clear[3]), tolerance=2)


def rename_text(desktop, trace):
    desktop.text("wrong")
    desktop.key("Shift+Home", "Ctrl+x")
    trace(b"files-clipboard set")
    assert desktop.run("wl-paste", "--type", "text/plain").strip() == b"wrong"
    desktop.text("renamed")


def edit_path(desktop, trace, focus):
    desktop.step("see the Files location caret, focus border and selection")
    bounds = (0, 0, 1450, 78)

    def find_caret(frame):
        return field_caret(frame, focus)

    before = desktop.until_frame(
        lambda frame: find_caret(frame.crop(*bounds)) is not None,
        trigger=lambda: desktop.key("Ctrl+l"),
    ).crop(*bounds)
    initial = find_caret(before)
    typed = desktop.until_frame(
        lambda frame: (caret := find_caret(frame.crop(*bounds))) is not None and caret > initial,
        trigger=lambda: desktop.text("W"),
    ).crop(*bounds)
    caret = find_caret(typed)
    desktop.region(
        bounds,
        lambda frame: find_caret(frame) is None and focus * 32 in frame.data,
    )
    trace(b"files-caret-idle")
    desktop.region(bounds, lambda frame: find_caret(frame) == caret)
    desktop.until_frame(
        lambda frame: bytes(SELECTION) * 32 in frame.crop(*bounds).data,
        trigger=lambda: desktop.key("Shift+Home"),
    )

    def cut():
        desktop.key("Ctrl+x")
        trace(b"files-clipboard set")

    desktop.until_frame(
        lambda frame: (
            focus * 32 in (pixels := frame.crop(*bounds).data)
            and bytes(SELECTION) * 32 not in pixels
        ),
        trigger=cut,
    )
    desktop.until_frame(
        lambda frame: find_caret(frame.crop(*bounds)) == caret,
        trigger=lambda: desktop.key("Ctrl+v"),
    )
    desktop.key("Escape")


def details_selection(frame):
    return LIST_SOFT * 16 in frame.crop(850, 110, 16, 6).data


def inspect_views(desktop, trace):
    def show_grid():
        click(desktop, grid_x, toggle_y)
        desktop.key("Home")
        trace(b"files-tile-symbols-ready")

    desktop.step("see a rounded row fill and separators in Details")

    with deadline("Details keyboard selection did not fill the row"):
        list_frame = desktop.until_frame(details_selection, trigger=lambda: desktop.key("Home"))

    list_x, toggle_y = next(
        (620 + offset // 3 + 10, y)
        for y in range(14, 58)
        if (offset := list_frame.row(y)[3 * 620 :].find(bytes(SELECTION) * 20)) >= 0
        and offset % 3 == 0
    )
    grid_x = list_x + 37

    row_rules = [y for y in range(124, 275) if list_frame.pixel(600, y) == RULE]

    desktop.step("click the grid segment and see the icon view")
    desktop.until_frame(
        lambda frame: (
            frame.pixel(grid_x, toggle_y) == SELECTION
            and frame.pixel(list_x, toggle_y) != SELECTION
        ),
        trigger=show_grid,
    )

    desktop.step("click a grid item and see its icon backing and filename pill")
    item = (370, 65, 200, 190)

    def icon_run(frame, y):
        left, _, width, _ = item
        return frame.row(y)[3 * left : 3 * (left + width)].find(bytes(FOLDER_RGB) * 55)

    unselected = desktop.until_frame(
        lambda frame: (
            bytes(FOLDER_RGB) * 55 in frame.crop(*item).data
            and bytes(ACCENT) * 16 not in frame.crop(*item).data
            and bytes(SELECTION) * 32 not in frame.crop(*item).data
        ),
        trigger=lambda: desktop.key("Escape"),
    )
    icon_y = next(y for y in range(85, 180) if icon_run(unselected, y) >= 0) + 15
    icon_x = item[0] + icon_run(unselected, icon_y) // 3

    with deadline("Grid click did not show a filename pill"):
        selected = desktop.until_frame(
            lambda frame: (
                bytes(ACCENT) * 16 in frame.crop(icon_x - 8, icon_y + 35, 136, 88).data
                and bytes(SELECTION) * 32 not in frame.crop(*item).data
            ),
            trigger=lambda: click(desktop, icon_x + 30, icon_y),
        )

    assert len(row_rules) >= 3, row_rules
    assert all(list_frame.pixel(850, y) == RULE for y in row_rules)
    assert selected.pixel(icon_x - 4, icon_y) != unselected.pixel(icon_x - 4, icon_y)
    assert selected.pixel(icon_x + 30, icon_y) == FOLDER_RGB
    assert selected.pixel(icon_x - 30, icon_y) == unselected.pixel(icon_x - 30, icon_y)
    desktop.step("click the details segment and see the rows return")
    desktop.until_frame(
        lambda frame: (
            row_pitch(frame) in (48, 49)
            and frame.pixel(list_x, toggle_y) == SELECTION
            and frame.pixel(grid_x, toggle_y) != SELECTION
        ),
        trigger=lambda: click(desktop, list_x, toggle_y),
    )


def row_pitch(frame):
    rules = [
        y
        for y in range(125, 365)
        if frame.pixel(600, y) == RULE and frame.pixel(600, y - 1) != RULE
    ]

    return rules[1] - rules[0] if len(rules) >= 2 else 0


def inspect_zoom(desktop):
    desktop.step("zoom details rows by keyboard and wheel and reset the size")
    desktop.until_frame(lambda frame: row_pitch(frame) in (48, 49))
    desktop.until_frame(
        lambda frame: row_pitch(frame) in (59, 60),
        trigger=lambda: desktop.key("Ctrl+="),
    )

    def wheel_out():
        desktop.pointer("move 600 200", "key 29 down", "scroll down", "key 29 up")

    desktop.until_frame(lambda frame: row_pitch(frame) in (48, 49), trigger=wheel_out)
    desktop.until_frame(
        lambda frame: row_pitch(frame) in (43, 44),
        trigger=lambda: desktop.key("Ctrl+-"),
    )

    desktop.step("zoom grid artwork and keep a separate details level")

    def grid_preview(frame, minimum):
        return any(bytes(FOLDER_RGB) * minimum in frame.row(y)[3 * 235 :] for y in range(80, 205))

    desktop.until_frame(
        lambda frame: grid_preview(frame, 65),
        trigger=lambda: desktop.key("Ctrl+2", "Home"),
    )
    desktop.until_frame(
        lambda frame: grid_preview(frame, 115),
        trigger=lambda: desktop.key("Ctrl+="),
    )
    desktop.until_frame(
        lambda frame: row_pitch(frame) in (43, 44),
        trigger=lambda: desktop.key("Ctrl+1"),
    )
    desktop.until_frame(
        lambda frame: row_pitch(frame) in (48, 49),
        trigger=lambda: desktop.key("Ctrl+0"),
    )
    desktop.key("Ctrl+2", "Ctrl+0", "Ctrl+1")


def inspect_grid_pitch(desktop, listed):
    desktop.step("measure consecutive grid rows and columns at all four zoom levels")
    folder = desktop.home / ".grid-pitch"
    folder.mkdir()

    for index in range(48):
        (folder / f"{index:02}").mkdir()

    open_path(desktop, folder, listed)

    artwork = re.compile(b"(?:" + re.escape(bytes(FOLDER_RGB)) + b"){30,}")

    def pitches(frame):
        first_row = None
        column_pitch = 0
        previous = False

        for y in range(82, 580):
            row = frame.row(y)[3 * 350 : 3 * 1250]
            first = artwork.search(row)

            if first and not previous:
                if first_row is not None:
                    return y - first_row, column_pitch

                second = artwork.search(row, first.end())

                if second:
                    first_row = y
                    column_pitch = (second.start() - first.start()) / 3

            previous = first is not None

        return 0, 0

    for icon, keys in (
        (48, ("Ctrl+2", "Ctrl+0", "Ctrl+-", "Ctrl+-")),
        (64, ("Ctrl+=",)),
        (96, ("Ctrl+=",)),
        (128, ("Ctrl+=",)),
    ):
        rows = (icon + 60) * 1.15
        columns = (icon + 40) * 1.15

        with deadline(f"Expected grid pitches {rows:.1f}×{columns:.1f}px at {icon}px artwork"):
            desktop.until_frame(
                lambda frame: all(
                    abs(measured - target) <= 1
                    for measured, target in zip(pitches(frame), (rows, columns), strict=True)
                ),
                trigger=lambda: desktop.key(*keys),
            )

    desktop.key("Ctrl+0", "Ctrl+1", "Alt+Home")
    listed(desktop.home)


def inspect_details(desktop, target, listed, open_row):
    fixtures = ((".hidden", 500), ("A.txt", 1100), ("B.txt", 8800))

    for name, size in fixtures:
        (target / name).write_bytes(bytes(size))

    open_row(desktop, target, listed)
    inspect_size_labels(desktop)

    for name, _ in fixtures:
        (target / name).unlink()

    desktop.key("Alt+Home")
    listed(desktop.home)
    desktop.pointer("move 400 77", "button left down", "button left up")


def inspect_size_labels(desktop):
    desktop.step("show hidden files with Ctrl+H and see tabular size labels")
    frame = desktop.until_frame(
        lambda frame: row_pitch(frame) == 48 and frame.pixel(600, 242) != RULE
    )
    rule_y = next(y for y in range(125, 160) if frame.pixel(600, y) == RULE)
    left = next(x for x in range(200, 600) if frame.pixel(x, rule_y) == RULE)
    right = next(x for x in range(610, frame.width) if frame.pixel(x, rule_y) != RULE)
    size_left = left + (right - left) * 47 // 100
    size_right = size_left + (right - size_left) // 4
    first = (size_left + 4, rule_y - 37, 58, 25)
    second = (first[0], first[1] + 48, first[2], first[3])

    def labels(frame):
        return frame.crop(*first), frame.crop(*second)

    def digits(frame):
        upper, lower = labels(frame)
        suffix = upper.crop(27, 0, 27, upper.height)

        return (
            upper != lower
            and suffix == lower.crop(27, 0, 27, lower.height)
            and len(set(suffix.data)) > 3
        )

    details = desktop.until_frame(digits)
    before = labels(details)

    for label in before:
        ink = [
            x
            for x in range(label.width)
            if any(min(label.pixel(x, y)) > 85 for y in range(label.height))
        ]
        assert 39 <= ink[-1] - ink[0] <= 45, ink

    desktop.until_frame(
        lambda frame: labels(frame)[0] != before[0] and labels(frame)[1] == before[0],
        trigger=lambda: desktop.key("Ctrl+h"),
    )
    desktop.until_frame(
        lambda frame: labels(frame) == before,
        trigger=lambda: desktop.key("Ctrl+h"),
    )

    desktop.step("sort details by size and see a chevron in the header")
    marker = (size_right - 31, 65, 27, 28)
    original = details.crop(*marker)

    def sort_size():
        desktop.pointer(f"move {size_left + 18} 77", "button left down", "button left up")

    def chevron(frame, descending):
        area = frame.crop(*marker)
        points = [
            (x, y)
            for y in range(area.height)
            for x in range(area.width)
            if area.pixel(x, y) != original.pixel(x, y)
        ]

        if not points:
            return False

        left = min(x for x, _ in points)
        right = max(x for x, _ in points)
        middle = (left + right) // 2
        wing = [y for x, y in points if x in (left, right)]
        tip = [y for x, y in points if x == middle]

        return (
            right - left >= 5
            and tip
            and (max(tip) > max(wing) if descending else min(tip) < min(wing))
        )

    desktop.until_frame(lambda frame: chevron(frame, False), trigger=sort_size)
    desktop.until_frame(lambda frame: chevron(frame, True), trigger=sort_size)
