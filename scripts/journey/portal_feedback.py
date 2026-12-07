"""Real pointer and frame assertions for portal controls."""

from frame_pixels import Frame
from pointer_feedback import assert_cursor, cursor_pixels, cursor_theme
from visuals import deadline

SCALE = 1.15


def frontend_restart(desktop, bus):
    from host import child
    from portal_cases import SCREENSHOT, next_overlay
    from sharing import start_frontend

    desktop.step("dismiss a pending color pick when its private portal frontend exits")
    point = (120, 120)
    original = desktop.until_frame(lambda _: True).pixel(*point)

    with next_overlay(desktop, "wm-share") as mapped:
        bus.call("PickColor", "sa{sv}", ("", {}), SCREENSHOT)
        mapped()

    desktop.pointer("move 120 120")
    assert_crosshair(desktop, *point)
    desktop.portal_frontend.terminate()
    desktop.portal_frontend.wait(timeout=10)
    desktop.until_frame(lambda frame: frame.pixel(*point) == original)
    assert_cursor(desktop, *point, "default", "left_ptr")
    desktop.portal_frontend = start_frontend(desktop.stack, desktop.env, child)


def click(desktop, x, y):
    desktop.pointer(
        f"move {round(x * SCALE)} {round(y * SCALE)}", "button left down", "button left up"
    )


def assert_crosshair(desktop, x, y):
    """Match both horizontal wings of the themed cursor at the hotspot."""
    root, nominal = cursor_theme(desktop)
    samples = cursor_pixels(root / "crosshair", nominal)
    left = [sample for sample in samples if sample[0] <= -4 and abs(sample[1]) <= 1]
    right = [sample for sample in samples if sample[0] >= 4 and abs(sample[1]) <= 1]

    with deadline("capture crosshair"):
        plain = Frame.parse(desktop.run("grim", "-t", "ppm", "-"))
        cursor = Frame.parse(desktop.run("grim", "-c", "-t", "ppm", "-"))

    def matching(wing, offset_x, offset_y):
        hits = 0

        for dx, dy, red, green, blue in wing:
            point = (x + dx + offset_x, y + dy + offset_y)
            actual = cursor.pixel(*point)
            unchanged = plain.pixel(*point)
            expected = (red, green, blue)
            before = max(abs(a - b) for a, b in zip(unchanged, expected, strict=True))
            after = max(abs(a - b) for a, b in zip(actual, expected, strict=True))
            hits += after + 4 < before

        return hits / len(wing)

    # A fractional cursor may cover parts of two adjacent output pixels.
    score = max(
        min(matching(left, dx, dy), matching(right, dx, dy))
        for dx in range(-2, 3)
        for dy in range(-2, 3)
    )
    assert score >= 0.4, (x, y, score)


def portal_disabled(desktop, x, y):
    """A disabled action retains its appearance and arrow cursor after a click."""
    x, y = round(x * SCALE), round(y * SCALE)
    crop = (x - 3, y - 3, 7, 7)
    desktop.pointer(f"move {x} {y}")
    assert_cursor(desktop, x, y, "default", "left_ptr")
    before = desktop.until_frame(lambda _: True).crop(*crop)
    desktop.pointer("button left down")
    assert_cursor(desktop, x, y, "default", "left_ptr")
    pressed = desktop.until_frame(lambda _: True).crop(*crop)
    assert pressed.max_difference(before) <= 2
    desktop.pointer("button left up")


def portal_button(desktop, x, y, *, away=(100, 150)):
    """Exercise an enabled action without dispatching it. Points are logical."""
    x, y = round(x * SCALE), round(y * SCALE)
    crop = (x - 3, y - 3, 7, 7)
    move_away = f"move {away[0]} {away[1]}"
    move_over = f"move {x} {y}"
    desktop.pointer(move_away)
    before = desktop.until_frame(lambda _: True).crop(*crop)

    def transition(command, predicate):
        return desktop.until_frame(
            lambda frame: predicate(frame.crop(*crop)),
            trigger=lambda: desktop.pointer(command),
        ).crop(*crop)

    with deadline(f"portal hover at {x},{y}"):
        hover = transition(move_over, lambda frame: frame.max_difference(before) > 3)
        assert_cursor(desktop, x, y, "pointer", "hand2", "hand1")

    with deadline(f"portal press at {x},{y}"):
        pressed = transition("button left down", lambda frame: frame.max_difference(hover) > 2)

    with deadline(f"portal cancellation at {x},{y}"):
        transition(
            move_away,
            lambda frame: frame.max_difference(pressed) > 3 and frame.max_difference(hover) > 3,
        )
        desktop.pointer("button left up")


def region_controls(desktop):
    """Exercise actions and grab cursors before returning to the picker."""
    desktop.step("keep unavailable region actions inert and cancel with Back")
    portal_disabled(desktop, 626, 858)
    portal_disabled(desktop, 1000, 858)
    desktop.pointer("move 300 300")
    assert_crosshair(desktop, 300, 300)
    desktop.pointer("button left down", "move 1150 987")
    assert_crosshair(desktop, 1150, 987)

    # The release removes the thirds grid. Wait for that frame before
    # capturing the resize cursor that replaces the drag crosshair.
    edge = (450, 496, 24, 9)
    grid = (412, 387, 10, 20)
    before = desktop.until_frame(lambda _: True).crop(*edge)

    with deadline("the dragged region did not shrink to the pointer"):
        held = desktop.until_frame(
            lambda frame: frame.crop(*edge).max_difference(before) > 10,
            trigger=lambda: desktop.pointer("move 650 500"),
        ).crop(*grid)

    with deadline("the region guides did not clear after release"):
        desktop.until_frame(
            lambda frame: frame.crop(*grid).max_difference(held) > 3,
            trigger=lambda: desktop.pointer("button left up"),
        )

    assert_cursor(desktop, 650, 500, "nwse-resize", "bottom_right_corner")
    portal_button(desktop, 1000, 858)
    portal_button(desktop, 893, 858)
