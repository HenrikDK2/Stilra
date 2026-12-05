"""Night light on the headless PQ output: color temperature, schedules, fade."""

import calendar

from color_tuning_flow import PATCH, pq_code, reconfigure, show_patch
from flow_session import session

WHITE = pq_code(203)
ON = "output {\n night-temperature = 3400\n"
SCHEDULE = " night-from = 21:00\n night-to = 07:00\n"
SUN = " latitude = 59.9\n longitude = 10.7\n night-from = sunset\n night-to = sunrise\n"


def clock(hour, minute=0, second=0):
    """Unix time of that UTC time of day on 2026-12-05."""
    return str(calendar.timegm((2026, 12, 5, hour, minute, second)))


def white(s):
    show_patch(s, "255 255 255")

    return s.frame().pixel(*PATCH)


def assert_warm(codes):
    red, green, blue = codes
    assert abs(red - WHITE) <= 2 and blue < green < red, codes


def assert_neutral(codes):
    assert all(abs(code - WHITE) <= 2 for code in codes), codes


def timed(at, text, scale="1", timezone="UTC"):
    env = {"TZ": timezone, "WM_TEST_CLOCK": at, "WM_TEST_TIME_SCALE": scale}

    return session("--hdr", "on", env=env, config=text + "}\n")


def color_night_light():
    # Always on: warmer than neutral, red keeps full white. Reload clears it.
    with session("--hdr", "on", config=ON + "}\n") as s:
        warm = white(s)
        assert_warm(warm)

        reconfigure(s, "output {\n night-temperature = 2500\n}\n")
        warmer = s.frame().pixel(*PATCH)
        assert_warm(warmer)
        assert warmer[2] < warm[2] and warmer[1] < warm[1], (warm, warmer)

        reconfigure(s, "")
        assert_neutral(s.frame().pixel(*PATCH))
        s.finish()


def color_night_schedule():
    for at, text, warm, timezone in (
        (clock(22), ON + SCHEDULE, True, "UTC"),
        (clock(12), ON + SCHEDULE, False, "UTC"),
        (clock(2), ON + SCHEDULE, True, "/dev/null/missing-timezone"),
        (clock(22), ON + SUN, True, "UTC"),
        (clock(12), ON + SUN, False, "UTC"),
    ):
        with timed(at, text, timezone=timezone) as s:
            (assert_warm if warm else assert_neutral)(white(s))
            s.finish()


def color_night_fade():
    # 20:59:59 at 1000x: the schedule switches after 1 ms and the 30 s fade takes 30 ms.
    with timed(clock(20, 59, 59), ON + SCHEDULE + " night-fade = 30s\n", "1000") as s:
        assert_warm(white(s))
        events = s.finish()

    assert ["night-kelvin", "3400"] in [row[:2] for row in events], events
