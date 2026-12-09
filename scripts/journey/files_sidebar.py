"""Verify sidebar disclosure, destinations and the Empty button."""

from directory_events import CREATE, MODIFY, MOVED_TO, DirectoryEvents
from files_drag_trash import (
    EMPTY,
    FOCUS,
    LIST_SOFT,
    click,
    confirm_action,
    confirm_frame,
    trash_button,
)
from files_feedback import assert_cursor, check_places_feedback
from files_fixture import save_preview
from visuals import deadline


SIDEBAR_LEFT = 82
SIDEBAR = (SIDEBAR_LEFT, 60, 283, 465)


def inspect_sidebar_empty(desktop, trash, listed):
    desktop.step("see the selected Trash row's Empty button at rest, on hover, and on focus")
    x, y = trash_button(desktop)
    click(desktop, x - 65, y)
    listed(trash[0])
    desktop.pointer("move 350 190")
    sample = (x - 3, y - 3, 6, 6)
    focus_rect = (x - 16, y - 13, 60, 12)

    with deadline("the selected Trash row hid Empty's idle background"):
        frame = desktop.until_frame(
            lambda shot: (
                shot.crop(*sample).data == EMPTY * 36 and shot.pixel(x - 70, y) == tuple(LIST_SOFT)
            )
        )

    assert FOCUS not in frame.crop(*focus_rect).data
    save_preview(desktop, frame, "sidebar-empty-idle", (SIDEBAR_LEFT, 60, 283, 294))
    idle = frame.crop(*sample)

    with deadline("Empty kept its idle background on hover"):
        hover = desktop.until_frame(
            lambda shot: shot.crop(*sample).max_difference(idle) > 4,
            trigger=lambda: desktop.pointer(f"move {x} {y}"),
        )

    assert FOCUS not in hover.crop(*focus_rect).data

    desktop.pointer("move 350 190")

    with deadline("Right arrow did not focus Empty"):
        desktop.until_frame(
            lambda shot: FOCUS * 8 in shot.crop(*focus_rect).data,
            trigger=lambda: desktop.key("Right"),
        )

    confirm_frame(desktop, "Enter did not open focused Empty", lambda: desktop.key("Return"))

    with deadline("Escape did not dismiss Empty Trash"):
        desktop.until_frame(
            lambda shot: confirm_action(shot) is None,
            trigger=lambda: desktop.key("Escape"),
        )


def sidebar_frame(desktop, state, predicate, *, trigger=None):
    last = None

    def observe(frame):
        nonlocal last
        last = frame

        return predicate(frame)

    try:
        with deadline(f"the Files sidebar did not reach {state}"):
            frame = desktop.until_frame(observe, trigger=trigger)
    except AssertionError:
        if last is not None:
            save_preview(desktop, last, f"sidebar-{state}-failed", SIDEBAR)

        raise

    save_preview(desktop, frame, f"sidebar-{state}", SIDEBAR)

    return frame


def ink(frame, rect):
    area = frame.crop(*rect)
    return [
        (x, y) for y in range(area.height) for x in range(area.width) if min(area.pixel(x, y)) > 130
    ]


def right_chevron(frame, x, y):
    points = ink(frame, (x - 9, y - 9, 18, 18))

    if not points:
        return False

    columns, rows = zip(*points)

    return max(rows) - min(rows) > max(columns) - min(columns)


def luminance(rgb):
    channels = [component / 255 for component in rgb]
    linear = [
        channel / 12.92 if channel <= 0.04045 else ((channel + 0.055) / 1.055) ** 2.4
        for channel in channels
    ]

    return sum(value * weight for value, weight in zip(linear, (0.2126, 0.7152, 0.0722)))


def contrast(frame, rect, backdrop):
    colors = frame.crop(*rect).data
    ink_level = max(luminance(colors[index : index + 3]) for index in range(0, len(colors), 3))

    return (ink_level + 0.05) / (luminance(frame.pixel(*backdrop)) + 0.05)


def inspect_shipped_sidebar(desktop, trash, listed):
    desktop.step("see native Files sidebar contrast with the shipped theme at 1.15")
    arrow = (118, 90)
    target = (167, 88)
    backdrop = (282, 88)
    focus = (99, 82, 5, 15)
    focus_ink = bytes.fromhex("f7b54a")

    def heading(frame):
        return contrast(frame, (132, 81, 57, 16), backdrop) >= 4.5

    def check(frame, name, y=90, background=backdrop):
        label = contrast(frame, (132, y - 10, 57, 20), background)
        icon = contrast(frame, (110, y - 9, 17, 18), background)
        assert label >= 4.5 and icon >= 3, (name, label, icon)
        print(f"Files sidebar {name}: text {label:.2f}:1, icon {icon:.2f}:1", flush=True)

    idle = sidebar_frame(
        desktop,
        "shipped-idle",
        lambda shot: (
            shot.pixel(*backdrop) == (20, 22, 28)
            and heading(shot)
            and bool(ink(shot, (110, 81, 17, 18)))
        ),
    )
    check(idle, "idle")
    focused = sidebar_frame(
        desktop,
        "shipped-keyboard-focus",
        lambda shot: focus_ink in shot.crop(*focus).data,
        trigger=lambda: desktop.key("F6", "Home"),
    )
    check(focused, "keyboard focus")
    desktop.key("F6")

    hover = sidebar_frame(
        desktop,
        "shipped-hover",
        lambda shot: shot.pixel(*backdrop)[0] >= idle.pixel(*backdrop)[0] + 13,
        trigger=lambda: desktop.pointer(f"move {target[0]} {target[1]}"),
    )
    assert_cursor(desktop, "pointer")
    check(hover, "hover")
    pressed = sidebar_frame(
        desktop,
        "shipped-pressed",
        lambda shot: (
            shot.pixel(*backdrop)[0] >= hover.pixel(*backdrop)[0] + 5
            and right_chevron(shot, *arrow)
        ),
        trigger=lambda: desktop.pointer("button left down"),
    )
    check(pressed, "pressed and collapsed")
    sidebar_frame(
        desktop,
        "shipped-collapsed",
        lambda shot: (
            right_chevron(shot, *arrow)
            and len(ink(shot, (SIDEBAR_LEFT + 108, 108, 26, 23))) > 15
            and shot.crop(170, 104, 35, 8).data == bytes(idle.pixel(*backdrop)) * 280
        ),
        trigger=lambda: desktop.pointer("button left up"),
    )

    trash_ink = (132, 186, 57, 18)
    devices_ink = (132, 291, 68, 17)
    sidebar_frame(
        desktop,
        "shipped-expanded",
        lambda shot: (
            not right_chevron(shot, *arrow)
            and shot.crop(*trash_ink).max_difference(idle.crop(*trash_ink)) <= 1
            and shot.crop(*devices_ink).max_difference(idle.crop(*devices_ink)) <= 1
        ),
        trigger=lambda: desktop.key("Return"),
    )

    with deadline("the restored Trash destination did not open"):
        click(desktop, 165, 195)
        listed(trash[0])

    selected = sidebar_frame(
        desktop,
        "shipped-selected",
        lambda shot: (
            contrast(shot, (110, 186, 17, 18), (235, 195)) >= 3
            and shot.pixel(235, 195)[0] >= idle.pixel(235, 195)[0] + 10
        ),
        trigger=lambda: desktop.pointer("move 350 190"),
    )
    check(selected, "selected", y=195, background=(235, 195))
    assert selected.pixel(285, 195) != selected.pixel(235, 195)
    click(desktop, 165, 120)
    listed(desktop.home)
    desktop.key("F6")


def inspect_sidebar(desktop, folder, bookmarks, listed):
    desktop.step("collapse Places and Bookmarks, reopen them, and visit their destinations")
    compact_bookmarks = (SIDEBAR_LEFT + 108, 108, 26, 23)
    compact_devices = (SIDEBAR_LEFT + 51, 253, 68, 16)
    devices_label = (SIDEBAR_LEFT + 51, 290, 68, 17)
    contents = bookmarks.read_bytes()
    arrow_x = SIDEBAR_LEFT + 36

    def expanded(frame):
        return len(ink(frame, devices_label)) > 15 and not right_chevron(frame, arrow_x, 90)

    sidebar_frame(desktop, "expanded", expanded)
    sidebar_frame(
        desktop,
        "places-collapsed",
        lambda shot: len(ink(shot, compact_bookmarks)) > 15 and right_chevron(shot, arrow_x, 90),
        trigger=lambda: click(desktop, SIDEBAR_LEFT + 85, 88),
    )
    sidebar_frame(desktop, "places-reopened", expanded, trigger=lambda: desktop.key("Return"))
    sidebar_frame(
        desktop,
        "bookmarks-collapsed",
        lambda shot: (
            len(ink(shot, compact_devices)) > 15
            and right_chevron(shot, arrow_x, 231)
            and shot.pixel(SIDEBAR_LEFT + 220, 246) == shot.pixel(SIDEBAR_LEFT + 8, 246)
        ),
        trigger=lambda: click(desktop, SIDEBAR_LEFT + 236, 229),
    )
    sidebar_frame(
        desktop,
        "bookmarks-reopened",
        lambda shot: expanded(shot) and not right_chevron(shot, arrow_x, 231),
        trigger=lambda: click(desktop, SIDEBAR_LEFT + 65, 229),
    )

    assert bookmarks.read_bytes() == contents
    click(desktop, SIDEBAR_LEFT + 82, 120)
    listed(desktop.home)
    pin_by_drag(desktop, bookmarks, contents, expanded)
    click(desktop, SIDEBAR_LEFT + 83, 262)
    listed(folder)
    desktop.key("F6")


def pin_by_drag(desktop, bookmarks, contents, expanded):
    """Drag the first Home folder onto the Devices heading: it pins after the bookmarks."""
    desktop.step("pin a folder by dragging it onto the end of Bookmarks")
    x, y = 600, 113
    target = (SIDEBAR_LEFT + 72, 299)

    with DirectoryEvents(bookmarks.parent, CREATE | MODIFY | MOVED_TO) as events:
        desktop.pointer(f"move {x} {y}", "button left down", f"move {x - 20} {y + 4}")
        desktop.pointer(f"move {target[0]} {target[1]}", "button left up")
        assert b"bookmarks" in events.names(timeout=5), "the dragged folder was not pinned"

    added = bookmarks.read_text().splitlines()[-1]
    assert added.startswith(desktop.home.as_uri() + "/"), added
    # Restore the list so the Devices heading stays where later steps look for it.
    bookmarks.write_bytes(contents)
    sidebar_frame(desktop, "bookmarks-restored", expanded)


def inspect_devices(desktop):
    desktop.step("collapse and expand Devices with a removable drive present")
    arrow_x, header_y = SIDEBAR_LEFT + 36, 299
    eject_x = SIDEBAR_LEFT + 242
    # Local mounts can precede the private drive. Locate its action in the trailing column.
    glyph_column = (eject_x - 4, 321, 9, 190)
    body_column = (SIDEBAR_LEFT + 28, 317, 50, 180)

    def collapsed(frame):
        backdrop = bytes(frame.pixel(SIDEBAR_LEFT + 8, 317))
        width, height = body_column[2:]

        return right_chevron(frame, arrow_x, header_y) and frame.crop(
            *body_column
        ).data == backdrop * (width * height)

    def eject_target(frame):
        points = ink(frame, glyph_column)

        if len(points) <= 12:
            return None

        rows = [y for _, y in points]

        return eject_x, glyph_column[1] + (min(rows) + max(rows)) // 2

    def expanded(frame):
        at = eject_target(frame)

        if at is None or right_chevron(frame, arrow_x, header_y):
            return False

        # Wait for the bottom caption as well as the first line and its action.
        _, y = at

        return len(ink(frame, (SIDEBAR_LEFT + 51, y + 28, 90, 21))) > 12

    def toggle():
        click(desktop, SIDEBAR_LEFT + 72, header_y)

    sidebar_frame(desktop, "devices-collapsed", collapsed, trigger=toggle)
    frame = sidebar_frame(desktop, "devices-expanded", expanded, trigger=toggle)

    return eject_target(frame)


def browse(desktop, folder, thumbnail, listed, open_row):
    desktop.step("browse Pictures and bookmark Screenshots")
    desktop.region((110, 75, 235, 440), lambda shot: bytes((236, 21, 161)) * 6 in shot.data)
    check_places_feedback(desktop, lambda: listed(folder.parent))

    desktop.key("F6")
    open_row(desktop, folder, listed)
    bookmarks = desktop.home / "config/gtk-3.0"
    bookmarks.mkdir(exist_ok=True)

    with DirectoryEvents(bookmarks, CREATE | MODIFY | MOVED_TO) as events:
        desktop.key("Ctrl+d")
        assert b"bookmarks" in events.names(timeout=5)

    assert folder.as_uri() in (bookmarks / "bookmarks").read_text()
    inspect_sidebar(desktop, folder, bookmarks / "bookmarks", listed)

    desktop.step("switch file views and see image pixels in the grid thumbnail")
    desktop.key("Ctrl+2")
    desktop.region((430, 90, 580, 280), lambda shot: bytes((235, 21, 161)) * 8 in shot.data)
    desktop.key("Ctrl+1", "Home")
    assert thumbnail.stat().st_mode & 0o777 == 0o600
