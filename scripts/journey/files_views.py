"""Verify Files details rows and tiles through real input and frames."""

import re

from files_drag_trash import LIST_SOFT, click, open_path
import files_feedback
from files_fixture import FOLDER_RGB, fixture_png
from shell_cases import changed
from visuals import deadline


SELECTION = (43, 82, 125)
RULE = (113, 90, 139)
CARD = (73, 51, 102)
ACCENT = (18, 102, 170)


def context_menu(desktop, row, trace):
    x, y = row
    offset = (12, 14, 312, 180)

    if desktop.shot:
        # A right click can highlight the row before the popup reaches the compositor.
        offset = tuple(map(desktop.shot.px, (40, 155, 150, 85)))

    dx, dy, width, height = offset
    bounds = (x + dx, y + dy, width, height)
    baseline = desktop.until_frame(lambda _: True).crop(*bounds)
    click(desktop, x, y, "right")
    trace(b"files-menu-ready")

    if desktop.shot:
        return desktop.until_frame(lambda frame: frame.crop(*bounds).max_difference(baseline) > 20)

    changed(desktop, bounds, baseline)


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
    padding = (x + 80, y + 6)
    files_feedback.hover_and_cancel(desktop, (x + width - 34, y + 28), padding)

    for row, sections in ((2, 1), (3, 1), (4, 1), (5, 2), (6, 2), (7, 3), (8, 4)):
        center = y + round((24 + row * 32 + sections * 8) * 1.15)
        files_feedback.hover_and_cancel(desktop, (x + width - 34, center), padding)

    desktop.pointer(f"move {x + 80} {y + 60}")
    hover = desktop.region(rect, lambda area: area.pixel(width - 28, 61) != CARD)
    assert hover.pixel(width - 28, 61) != ACCENT
    files_feedback.assert_cursor(desktop, "pointer")
    desktop.pointer("button left down")
    desktop.region(rect, lambda area: area.pixel(width - 28, 61) != hover.pixel(width - 28, 61))
    desktop.pointer(f"move {padding[0]} {padding[1]}", "button left up")
    desktop.region(rect, lambda area: area.pixel(width + 18, 74) == baseline.pixel(width + 18, 74))
    files_feedback.assert_cursor(desktop, "default")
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
    files_feedback.hover_and_cancel(desktop, (x + width + 140, y + 66), (x + width + 35, y + 43))
    other = (x + width + 140, y + child_top + height - 31)
    files_feedback.hover_and_cancel(desktop, other, (x + width + 35, y + 43))
    files_feedback.capture_open_with(desktop, x, y, trace, other)
    desktop.pointer("move 120 380")
    clear = (x, y + 45, rect[2], rect[3] - 45)
    desktop.golden(clear, baseline.crop(0, 45, clear[2], clear[3]), tolerance=2)


def rename_text(desktop, trace):
    desktop.text("wrong")
    desktop.key("Shift+Home", "Ctrl+x")
    trace(b"files-clipboard set")
    assert desktop.run("wl-paste", "--type", "text/plain").strip() == b"wrong"
    desktop.text("renamed")


def details_selection(frame):
    return LIST_SOFT * 16 in frame.crop(850, 110, 16, 6).data


def view_segments(frame):
    list_x, y = next(
        (620 + offset // 3 + 10, y)
        for y in range(14, 58)
        if (offset := frame.row(y)[3 * 620 :].find(bytes(SELECTION) * 20)) >= 0 and offset % 3 == 0
    )
    return list_x, list_x + 37, y


def inspect_views(desktop, trace):
    def show_grid():
        click(desktop, grid_x, toggle_y)
        desktop.pointer("move 120 380")
        desktop.key("Home")
        trace(b"files-tile-symbols-ready")

    desktop.step("see a rounded row fill and separators in Details")

    with deadline("Details keyboard selection did not fill the row"):
        list_frame = desktop.until_frame(details_selection, trigger=lambda: desktop.key("Home"))

    list_x, grid_x, toggle_y = view_segments(list_frame)

    desktop.step("see toolbar feedback and cancel window actions")

    for offset in (108, 68, 26):
        files_feedback.hover_and_cancel(desktop, (list_frame.width - offset, 30), (120, 380))

    desktop.step("hold a selected Details row")
    row_rules = [y for y in range(124, 275) if list_frame.pixel(600, y) == RULE]
    row = (842, 109, 16, 8)

    with deadline("Details selection did not show a held press"):
        desktop.pointer("move 850 113", "button left down")
        desktop.region(row, lambda area: area.max_difference(list_frame.crop(*row)) > 4)
        files_feedback.assert_cursor(desktop, "pointer")
        desktop.pointer("move 120 380", "button left up")
        desktop.golden(row, list_frame.crop(*row), tolerance=2)

    desktop.step("click the grid segment and see the icon view")
    files_feedback.hover_action(desktop, (grid_x, toggle_y))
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

    backing = (icon_x - 4, icon_y, 3, 5)

    with deadline("Grid hover did not tint the icon backing"):
        hover = desktop.until_frame(
            lambda frame: frame.crop(*backing).max_difference(unselected.crop(*backing)) > 3,
            trigger=lambda: desktop.pointer(f"move {icon_x + 30} {icon_y}"),
        )
        files_feedback.assert_cursor(desktop, "pointer")
        desktop.pointer("button left down")
        desktop.region(backing, lambda area: area.max_difference(hover.crop(*backing)) > 3)

    desktop.pointer("button left up")

    with deadline("Grid click did not show a filename pill"):
        selected = desktop.until_frame(
            lambda frame: (
                bytes(ACCENT) * 16 in frame.crop(icon_x - 8, icon_y + 35, 136, 88).data
                and bytes(SELECTION) * 32 not in frame.crop(*item).data
            ),
        )

    assert len(row_rules) >= 3, row_rules
    assert all(list_frame.pixel(850, y) == RULE for y in row_rules)
    assert selected.pixel(icon_x - 4, icon_y) != unselected.pixel(icon_x - 4, icon_y)
    assert selected.pixel(icon_x + 30, icon_y) == FOLDER_RGB
    assert selected.pixel(icon_x - 30, icon_y) == unselected.pixel(icon_x - 30, icon_y)
    files_feedback.capture_sort_menu(desktop, trace)
    desktop.step("click the details segment and see the rows return")
    files_feedback.hover_action(desktop, (list_x, toggle_y))

    def show_details():
        click(desktop, list_x, toggle_y)
        desktop.pointer("move 120 380")

    desktop.until_frame(
        lambda frame: (
            row_pitch(frame) in (48, 49)
            and frame.pixel(list_x, toggle_y) == SELECTION
            and frame.pixel(grid_x, toggle_y) != SELECTION
        ),
        trigger=show_details,
    )


def row_pitch(frame):
    rules = [
        y
        for y in range(125, 365)
        if frame.pixel(600, y) == RULE and frame.pixel(600, y - 1) != RULE
    ]

    return rules[1] - rules[0] if len(rules) >= 2 else 0


def verify_view_restart(desktop, env, config, source, file_window):
    folder = desktop.home / ".preferences"
    folder.mkdir()
    user_config = desktop.home / ".preferences-config"
    env = env | {"XDG_CONFIG_HOME": str(user_config)}

    for name in ("01", "02", "03", ".hidden"):
        (folder / name).mkdir()

    source = "# Distribution defaults\n" + source
    config.write_text(source)
    managed = user_config / "stilra/config.managed"
    managed.parent.mkdir(parents=True)
    managed.symlink_to(config)
    local = managed.with_name("config.local")
    assert not local.exists()
    desktop.step("change Files view, zoom and hidden files, then close the last window")

    def large_grid(frame):
        return any(bytes(FOLDER_RGB) * 115 in frame.row(y)[3 * 235 :] for y in range(80, 205))

    with file_window(desktop, folder, env) as (process, _, _):
        frame = desktop.until_frame(lambda frame: row_pitch(frame) in (48, 49))
        _, grid_x, toggle_y = view_segments(frame)
        click(desktop, 400, 77)
        desktop.key("Ctrl+-")
        click(desktop, grid_x, toggle_y)
        desktop.until_frame(
            large_grid,
            trigger=lambda: desktop.key("Ctrl+=", "Ctrl+h", "Home"),
        )
        desktop.key("Ctrl+w")
        assert process.wait(timeout=5) == 0

    desktop.step("reopen Files in Grid with both zoom levels and unrelated config intact")

    with file_window(desktop, folder, env) as (_, _, _):
        desktop.until_frame(large_grid)
        desktop.until_frame(
            lambda frame: row_pitch(frame) in (43, 44),
            trigger=lambda: desktop.key("Ctrl+1"),
        )

    assert config.read_text() == source
    saved = local.read_text()
    assert "hidden = yes" in saved
    assert "sort = name desc" in saved
    assert "archiver =" in source and "archiver =" not in saved
    assert not managed.with_name("config").exists()


def inspect_zoom(desktop, listed):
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

    desktop.step("keep the loaded thumbnail on the first frame after each grid zoom")
    folder = desktop.home / ".zoom-preview"
    folder.mkdir()
    (folder / "Folder").mkdir()
    preview = bytes((51, 185, 140))
    (folder / "photo.png").write_bytes(fixture_png(tuple(preview)))
    open_path(desktop, folder, listed)

    def artwork(frame, color, width):
        return any(color * width in frame.row(y)[3 * 235 :] for y in range(80, 205))

    desktop.until_frame(
        lambda frame: artwork(frame, preview, 70),
        trigger=lambda: desktop.key("Ctrl+2"),
    )
    enlarged = desktop.until_frame(
        lambda frame: artwork(frame, bytes(FOLDER_RGB), 115),
        trigger=lambda: desktop.key("Ctrl+="),
    )
    assert artwork(enlarged, preview, 100), "zoom-in frame replaced the thumbnail"
    restored = desktop.until_frame(
        lambda frame: (
            artwork(frame, bytes(FOLDER_RGB), 75) and not artwork(frame, bytes(FOLDER_RGB), 115)
        ),
        trigger=lambda: desktop.key("Ctrl+0"),
    )
    assert artwork(restored, preview, 70), "zoom reset frame replaced the thumbnail"
    desktop.key("Ctrl+1")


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
