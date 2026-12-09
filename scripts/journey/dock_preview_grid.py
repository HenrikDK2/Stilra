"""Exercise overflow using real GTK windows with distinguishable pixels."""

from pathlib import Path

import scroll_frames
from files_cases import click
from panel_sections import check_button_feedback
from visuals import FIELD_FOCUS, deadline, focused_bounds


SCALE = 1.15
RAIL = round(72 * SCALE)
GRID = (RAIL + round(12 * SCALE), 80, round(352 * SCALE), 285)
EXTRA = ((65, 123, 218), (134, 87, 181), (32, 142, 128), (185, 71, 51), (112, 145, 41))


def color_box(frame, color):
    left, top, width, height = GRID
    stripe = bytes(color) * 12
    rows = []

    for y in range(top, top + height):
        line = frame.row(y)[3 * left : 3 * (left + width)]
        start = line.find(stripe)

        if start >= 0:
            rows.append((left + start // 3, y, left + line.rfind(stripe) // 3 + 12))

    if not rows:
        return None

    return min(row[0] for row in rows), rows[0][1], max(row[2] for row in rows), rows[-1][1] + 1


def center(box):
    left, top, right, bottom = box
    return (left + right) // 2, (top + bottom) // 2


def aspect(box):
    left, top, right, bottom = box
    return (right - left) / (bottom - top)


def focus_ring(frame, x, top, bottom):
    marker = FIELD_FOCUS * 12
    return any(marker in frame.row(y)[3 * (x - 30) : 3 * (x + 30)] for y in range(top, bottom))


def focused_window(frame, color):
    bounds = focused_bounds(frame)
    return bounds is not None and frame.pixel(*center(bounds)) == color


def preview_grid(desktop, dock, first, single, launch):
    desktop.step("show four live thumbnails for a group of six real windows")
    processes = []

    try:
        for color in EXTRA:
            process, _ = launch(color, expect_focus=False)
            processes.append(process)

        grid_interactions(desktop, dock, first, single, processes[0])
    finally:
        for process in processes:
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=5)

        desktop.pointer("move 900 410")


def grid_interactions(desktop, dock, first, single, close):
    initial = (first, *EXTRA[:3])

    def show_first():
        with deadline("the compact grid did not show its first four real thumbnails"):
            return desktop.until_frame(
                lambda frame: all(color_box(frame, color) for color in initial),
                trigger=lambda: desktop.pointer(f"move {dock[0]} {dock[1]}"),
            )

    frame = show_first()
    boxes = [color_box(frame, color) for color in initial]
    points = [center(box) for box in boxes]
    left, right, lower_left, lower_right = points
    assert left[0] == lower_left[0] and right[0] == lower_right[0], boxes
    assert abs(left[1] - right[1]) <= 4 and abs(lower_left[1] - lower_right[1]) <= 4, boxes
    assert abs(right[0] - left[0] - round(184 * SCALE)) <= 1, boxes
    assert abs(lower_left[1] - left[1] - round(152 * SCALE)) <= 4, boxes
    assert not any(color_box(frame, color) for color in EXTRA[3:]), boxes
    assert not focused_window(frame, EXTRA[-2])

    original = color_box(single, first)
    assert abs(aspect(boxes[0]) / aspect(original) - 1) < 0.1, (original, boxes[0])
    assert all(
        box[2] - box[0] <= round(160 * SCALE) + 1 and box[3] - box[1] <= round(100 * SCALE) + 1
        for box in boxes
    ), boxes

    artifacts = Path("/workspace/.target")

    if artifacts.is_dir():
        renderer = desktop.env["STILRA_HEADLESS_RENDERER"]
        output = artifacts / f"dock-preview-grid-{renderer}.ppm"
        output.write_bytes(frame.crop(0, 0, 552, 440).ppm())

    desktop.step("move keyboard focus through the grid and reveal a third row")
    gap = (left[0] + right[0]) // 2
    middle = (left[1] + lower_left[1]) // 2
    click(desktop, gap, left[1])

    with deadline("the first preview did not show keyboard focus"):
        desktop.until_frame(
            lambda frame: focus_ring(frame, left[0], 0, middle),
            trigger=lambda: desktop.key("Down"),
        )

    desktop.key("Down")
    desktop.key("Right")

    def bottom_row(frame):
        return all(color_box(frame, color) for color in EXTRA[3:]) and not color_box(frame, first)

    with deadline("keyboard focus did not reveal the final row"):
        desktop.until_frame(
            lambda frame: bottom_row(frame) and focus_ring(frame, right[0], middle, 380),
            trigger=lambda: desktop.key("Down"),
        )

    desktop.key("Left")

    with deadline("Enter did not activate the selected preview"):
        desktop.until_frame(
            lambda frame: (
                focused_window(frame, EXTRA[-2]) and not focus_ring(frame, left[0], middle, 380)
            ),
            trigger=lambda: desktop.key("Return"),
        )

    desktop.step("scroll previews by wheel and scrollbar, then close a window by its card")
    desktop.pointer("move 900 410")
    shown = show_first()
    desktop.pointer(f"move {left[0]} {left[1]}")

    def landmark(frame):
        box = color_box(frame, first)
        return box[3] if box else None

    # The first wheel notch glides a fixed distance over several frames and then costs none.
    rest = landmark(shown)
    positions = scroll_frames.trace(desktop, landmark, lambda: desktop.pointer("scroll down"))
    scroll_frames.check_glide(
        "dock-previews",
        [rest, *positions],
        travel=round(72 * SCALE),
        direction=-1,
        tolerance=3,
        animated=desktop.env.get("WM_TEST_ANIMATIONS") != "off",
    )
    scroll_frames.shot(desktop, "sc2-previews-wheel-settled")

    with deadline("wheel scrolling did not show the last row"):
        desktop.until_frame(bottom_row, trigger=lambda: desktop.pointer("scroll down"))

    track_x = RAIL + round(374 * SCALE)
    track_top = left[1] - round(75 * SCALE)
    check_button_feedback(
        desktop, (track_x, track_top), (gap, track_top + 20), (track_x - 8, track_top, 16, 16)
    )

    with deadline("the scrollbar did not return to the first row"):
        frame = desktop.until_frame(
            lambda frame: all(color_box(frame, color) for color in initial),
            trigger=lambda: click(desktop, track_x, track_top),
        )

    close_x = RAIL + round(349 * SCALE)
    close_y = right[1] - round(67 * SCALE)
    assert any(
        min(frame.pixel(x, y)) > 150
        for y in range(close_y - 6, close_y + 7)
        for x in range(close_x - 6, close_x + 7)
    ), "compact close button is not visible at rest"
    check_button_feedback(desktop, (close_x, close_y), (gap, close_y))
    click(desktop, close_x, close_y)
    assert close.wait(timeout=5) == 0

    with deadline("the grid did not reflow after closing a window"):
        desktop.until_frame(
            lambda frame: color_box(frame, EXTRA[3]) and not color_box(frame, EXTRA[0])
        )
