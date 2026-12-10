"""Calendar controls and clock-anchored motion through the real panel."""

import time
from pathlib import Path

from apps import application
from dock_drag_fixture import panel_stopped
from files_cases import click
from panel_sections import PANEL_SCALE, check_button_feedback
from pointer_feedback import assert_cursor
from visuals import assert_frost, config_edit, deadline, first_map, frost_backdrop
from captures import capture


CALENDAR = (92, 692, 385, 388)
CLOCK = (41, 1039)
TITLE = (108, 811, 166, 25)
WEEKS = (111, 875, 22, 185)


def different(frame, baseline, point, threshold=25):
    return max(abs(a - b) for a, b in zip(frame.pixel(*point), baseline.pixel(*point))) > threshold


def focus_color(crop):
    """The most saturated warm pixel of a crop: its accent focus ring."""
    pixels = (crop.pixel(x, y) for y in range(crop.height) for x in range(crop.width))
    return max(pixels, key=lambda pixel: pixel[0] - pixel[2])


def ring_pixels(crop, ring, tolerance=24):
    return sum(
        max(abs(a - b) for a, b in zip(crop.pixel(x, y), ring)) <= tolerance
        for y in range(crop.height)
        for x in range(crop.width)
    )


def same_glyphs(crop, reference, tolerance=24):
    """Whether every bright text pixel of `reference` appears in `crop`."""
    glyphs = [
        (x, y)
        for y in range(reference.height)
        for x in range(reference.width)
        if min(reference.pixel(x, y)[:3]) > 200
    ]
    assert len(glyphs) > 20, "reference crop has no title glyphs"

    return all(
        max(abs(a - b) for a, b in zip(crop.pixel(x, y)[:3], reference.pixel(x, y)[:3]))
        <= tolerance
        for x, y in glyphs
    )


def calendar_feedback(desktop, frame):
    nav_y = 1080 - round((335 - 112) * PANEL_SCALE)
    original = frame.crop(*TITLE)
    next_month = (442, nav_y)
    previous = (405, nav_y)
    today = (351, nav_y)
    padding = (109, nav_y - 30)
    desktop.pointer(f"move {today[0]} {today[1]}")
    assert_cursor(desktop, *today, "default", "left_ptr")
    check_button_feedback(desktop, next_month, padding)
    desktop.golden(TITLE, original, tolerance=3)
    click(desktop, *next_month)
    desktop.region(TITLE, lambda crop: crop.max_difference(original) > 15)
    check_button_feedback(desktop, previous, padding)
    click(desktop, *previous)
    desktop.golden(TITLE, original, tolerance=3)
    click(desktop, *next_month)
    desktop.region(TITLE, lambda crop: crop.max_difference(original) > 15)
    check_button_feedback(desktop, today, padding)
    click(desktop, *today)
    desktop.golden(TITLE, original, tolerance=3)

    day = (278, 953)
    day_area = (day[0] - 12, day[1] - 12, 24, 24)
    check_button_feedback(desktop, day, padding, day_area)
    hover = desktop.until_frame(lambda _: True).crop(*day_area)
    click(desktop, *day)
    desktop.region(day_area, lambda crop: crop.max_difference(hover) > 6)

    desktop.key("Right")
    desktop.region(TITLE, lambda crop: crop.max_difference(original) > 15)
    desktop.key("Home")
    desktop.golden(TITLE, original, tolerance=3)
    desktop.pointer("move 280 875", "scroll down")
    desktop.region(TITLE, lambda crop: crop.max_difference(original) > 15)
    desktop.key("Page-Up")
    desktop.golden(TITLE, original, tolerance=3)

    desktop.pointer("move 94 697", "scroll down")
    desktop.key("Tab")
    previous_button = (388, nav_y - 15, 34, 30)
    focused = desktop.region(
        previous_button, lambda crop: crop.max_difference(frame.crop(*previous_button)) > 15
    )
    ring = focus_color(focused)
    desktop.golden(TITLE, original, tolerance=3)
    last_day = (414, 1034, 45, 28)
    assert ring_pixels(frame.crop(*last_day), ring) == 0, "last day was focused before Shift+Tab"

    # Shift+Tab wraps from the first control to the last visible day, whose
    # focus ring replaces the button ring in the same frame.
    with deadline("Shift+Tab did not move the focus ring to the last day"):
        desktop.until_frame(
            lambda shot: (
                ring_pixels(shot.crop(*last_day), ring) >= 40
                and ring_pixels(shot.crop(*previous_button), ring) == 0
            ),
            trigger=lambda: desktop.key("Shift+Tab"),
        )

    capture(desktop, "shift-tab-last-day")

    for _ in range(3):
        title = desktop.until_frame(lambda _: True).crop(*TITLE)
        desktop.key("Right")
        desktop.region(TITLE, lambda crop: crop.max_difference(title) > 15)

    last_day_focus = desktop.until_frame(lambda _: True).crop(*last_day)
    desktop.key("Space")
    desktop.region(last_day, lambda crop: crop.max_difference(last_day_focus) > 6)
    desktop.key("Home")
    desktop.golden(TITLE, original, tolerance=3)

    iso = frame.crop(*WEEKS)

    with config_edit(
        desktop, lambda config: config.replace("\npanel {", "\npanel {\n week = none", 1)
    ):
        desktop.region(WEEKS, lambda crop: crop.max_difference(iso) > 20)

    desktop.golden(WEEKS, iso, tolerance=3)


def calendar_surface(desktop):
    desktop.step("open the rounded calendar with a frosted gap beside the clock")

    with frost_backdrop(desktop) as backdrop:
        closed = backdrop.crop(*CALENDAR)
        check_button_feedback(desktop, CLOCK, (77, CLOCK[1]))

        with deadline("the calendar did not cover the stripes"):
            frame = desktop.until_frame(
                lambda frame: different(frame, backdrop, (466, 810)),
                trigger=lambda: click(desktop, *CLOCK),
            )

        assert not different(frame, backdrop, (85, 810), 12), "calendar crossed the rail gap"
        assert not different(frame, backdrop, (94, 697)), "calendar filled its rounded corner"
        assert_frost(frame, backdrop, (345, 734, 72, 12))

        calendar_feedback(desktop, frame)
        click(desktop, 94, 697)
        desktop.golden(CALENDAR, closed, tolerance=3)

        desktop.until_frame(
            lambda frame: different(frame, backdrop, (466, 810)),
            trigger=lambda: desktop.key("Super+n"),
        )
        click(desktop, 605, 820)
        desktop.golden(CALENDAR, closed, tolerance=3)

    return frame.crop(*TITLE)


def calendar_motion(desktop):
    desktop.step("reverse a partial calendar dismissal and hand off from Dashboard")
    desktop.pointer("move 650 450")
    backdrop = desktop.until_frame(lambda frame: frame.pixel(250, 1039) == frame.pixel(650, 450))
    center_y = CLOCK[1]

    def part(frame):
        return different(frame, backdrop, (126, center_y)) and not different(
            frame, backdrop, (447, center_y)
        )

    def opened(frame):
        return different(frame, backdrop, (455, center_y))

    def closed(frame):
        return not any(different(frame, backdrop, (x, center_y)) for x in (100, 126, 455))

    desktop.until_frame(part, trigger=lambda: click(desktop, *CLOCK))
    first = desktop.until_frame(opened)
    original = first.crop(*TITLE)
    desktop.key("Right")
    away = desktop.region(TITLE, lambda crop: crop.max_difference(original) > 15)
    desktop.until_frame(part, trigger=lambda: click(desktop, *CLOCK))
    desktop.until_frame(opened, trigger=lambda: click(desktop, *CLOCK))
    desktop.golden(TITLE, away, tolerance=3)
    desktop.until_frame(part, trigger=lambda: desktop.key("Escape"))
    desktop.until_frame(closed)

    dashboard = (230, 636)
    desktop.until_frame(
        lambda frame: different(frame, backdrop, dashboard),
        trigger=lambda: desktop.key("Super+s"),
    )

    def takeover(frame):
        calendar_visible = frame.crop(*TITLE).max_difference(original) <= 3
        assert not (calendar_visible and different(frame, backdrop, dashboard)), (
            "Calendar overlapped the closing Dashboard"
        )

        return calendar_visible

    desktop.until_frame(takeover, trigger=lambda: desktop.key("Super+n"))
    desktop.golden(TITLE, original, tolerance=3)
    desktop.until_frame(closed, trigger=lambda: click(desktop, 605, 820))


def animated_calendar(desktop):
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra/config"

    with panel_stopped(desktop):
        started = time.monotonic_ns()
        command = [
            "env",
            "WM_TEST_ANIMATIONS=on",
            "WM_TEST_TIME_SCALE=1",
            "STILRA_MOTION_SPEED=0.25",
            "panel",
            "--config",
            str(config),
        ]

        with application(desktop, command):
            first_map(desktop, rb'namespace="panel"', started)

            with deadline("Calendar reveal did not reach the expected frame", seconds=30):
                calendar_motion(desktop)
                reduced_motion(desktop)


def reduced_motion(desktop):
    desktop.step("open and close Calendar with animations disabled in config")
    backdrop = desktop.until_frame(lambda _: True)
    near, far = (126, CLOCK[1]), (455, CLOCK[1])

    def at_rest(frame, opened):
        reached_near = different(frame, backdrop, near)
        reached_far = different(frame, backdrop, far)
        assert reached_near == reached_far, "Calendar painted a partial frame with animations off"

        return reached_far == opened

    with config_edit(desktop, lambda config: config + "\nanimations {\n enabled = no\n}\n"):
        desktop.until_frame(
            lambda frame: at_rest(frame, True), trigger=lambda: desktop.key("Super+n")
        )
        desktop.until_frame(
            lambda frame: at_rest(frame, False), trigger=lambda: desktop.key("Escape")
        )


def calendar_focus(desktop, title):
    desktop.step("return keyboard input from Calendar to the focused terminal")
    command = [
        "foot",
        "-a",
        "calendar-focus",
        "--",
        "sh",
        "-c",
        'read -r line; [ "$line" = calendar-focus ]',
    ]

    with application(desktop, command) as terminal:
        desktop.mapped(rb'app_id=Some\("calendar-focus"\)')
        click(desktop, 700, 500)
        before = desktop.until_frame(lambda _: True)
        assert not same_glyphs(before.crop(*TITLE), title), "Calendar was open before Super+N"

        # Frost tints with the terminal behind it, so compare only the opaque
        # month title glyphs with those painted over the striped wallpaper.
        with deadline("Super+N did not open Calendar over the focused terminal"):
            desktop.until_frame(
                lambda frame: same_glyphs(frame.crop(*TITLE), title),
                trigger=lambda: desktop.key("Super+n"),
            )

        capture(desktop, "calendar-over-terminal")
        desktop.key("Escape")
        desktop.golden(CALENDAR, before.crop(*CALENDAR), tolerance=3)
        desktop.text("calendar-focus")
        desktop.key("Return")
        assert terminal.wait(timeout=5) == 0, "terminal did not receive keyboard input"


def exercise(desktop):
    calendar_focus(desktop, calendar_surface(desktop))
    animated_calendar(desktop)
