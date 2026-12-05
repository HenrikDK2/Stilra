"""Mouse settings from `input` blocks, applied live."""

from color_tuning_flow import reconfigure
from flow_session import line
from input_devices import (
    BTN_LEFT,
    BTN_RIGHT,
    EV_KEY,
    EV_REL,
    REL_WHEEL,
    REL_X,
    REL_Y,
    devices,
    motion,
    pointer_to_window,
)

MOUSE = ("mouse", "Test Mouse")


def moved(client, mouse, dx, gap_us):
    """Pixels the pointer moves for `dx` units arriving `gap_us` after the last frame."""
    mouse.send(2_000_000, (EV_REL, REL_Y, 1))
    first, _ = motion(client)
    mouse.send(2_000_000 + gap_us, (EV_REL, REL_X, dx))
    second, _ = motion(client)

    return second - first


def input_accel():
    with devices("", MOUSE) as (s, client, fakes):
        mouse = fakes["mouse"]
        pointer_to_window(client, mouse)

        # Flat gain is the default: the pointer follows the hand one to one.
        assert moved(client, mouse, 10, 8_000) == 10
        assert moved(client, mouse, 10, 100_000) == 10

        reconfigure(s, "input *mouse {\n speed = 1\n}\n")
        assert moved(client, mouse, 10, 8_000) == 20

        # Adaptive gain: slow moves shrink, fast moves grow.
        reconfigure(s, "input *mouse {\n accel = adaptive\n}\n")
        assert moved(client, mouse, 10, 100_000) == 8
        assert moved(client, mouse, 10, 1_000) == 25

        reconfigure(s, "input *mouse {\n accel = flat\n}\n")
        assert moved(client, mouse, 10, 8_000) == 10


def input_scroll():
    with devices("", MOUSE) as (s, client, fakes):
        mouse = fakes["mouse"]
        pointer_to_window(client, mouse)

        # A wheel detent away from the user scrolls the page up.
        mouse.send(3_000, (EV_REL, REL_WHEEL, 1))
        line(client.stderr, rb"^axis_source wheel$")
        line(client.stderr, rb"^axis vertical -10\.0$")

        reconfigure(s, "input *mouse {\n natural-scroll = yes\n}\n")
        mouse.send(4_000, (EV_REL, REL_WHEEL, 1))
        line(client.stderr, rb"^axis_source wheel$")
        line(client.stderr, rb"^axis vertical 10\.0$")


def input_buttons():
    with devices("input *mouse {\n left-handed = yes\n}\n", MOUSE) as (s, client, fakes):
        mouse = fakes["mouse"]
        pointer_to_window(client, mouse)

        # Left-handed mice swap primary and secondary buttons.
        mouse.send(3_000, (EV_KEY, BTN_LEFT, 1))
        line(client.stderr, rb"^button 273 down$")
        mouse.send(4_000, (EV_KEY, BTN_LEFT, 0))
        line(client.stderr, rb"^button 273 up$")

        reconfigure(s, "")
        mouse.send(5_000, (EV_KEY, BTN_LEFT, 1))
        line(client.stderr, rb"^button 272 down$")
        mouse.send(6_000, (EV_KEY, BTN_LEFT, 0))
        line(client.stderr, rb"^button 272 up$")

        # Names without a match keep their defaults.
        reconfigure(s, "input *keyboard* {\n left-handed = yes\n}\n")
        mouse.send(7_000, (EV_KEY, BTN_RIGHT, 1))
        line(client.stderr, rb"^button 273 down$")


INPUT_FLOWS = (input_accel, input_scroll, input_buttons)
