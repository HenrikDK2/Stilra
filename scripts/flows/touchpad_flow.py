"""Touchpad: taps, clicks, scrolling, acceleration, typing and palm rejection."""

from color_tuning_flow import reconfigure
from flow_session import line
from input_devices import (
    BTN_LEFT,
    EV_KEY,
    KEY_A,
    devices,
    lines_until,
    motion,
    pointer_to_window,
)

MOUSE = ("mouse", "Test Mouse")
PAD = ("touchpad", "Test Touchpad")
KEYBOARD = ("keyboard", "Test Keyboard")

MS = 1_000


def tap(pad, start_us, *fingers, hold_ms=50):
    """Touches down `(slot, x, y)` fingers and lifts them `hold_ms` later."""
    pad.down(start_us, *fingers)
    pad.up(start_us + hold_ms * MS, *(slot for slot, _, _ in fingers))


def clicks(client, pattern):
    """Button lines up to the first one matching `pattern`."""
    return [text for text in lines_until(client.stderr, pattern) if text.startswith("button")]


def touchpad_tap():
    with devices("", MOUSE, PAD) as (s, client, fakes):
        pad = fakes["touchpad"]
        pointer_to_window(client, fakes["mouse"])

        tap(pad, 1_000 * MS, (0, 500, 300))
        assert clicks(client, r"^button 272 up$") == ["button 272 down", "button 272 up"]

        # Two fingers click the secondary button, three the middle one.
        tap(pad, 2_000 * MS, (0, 400, 300), (1, 600, 300))
        assert clicks(client, r"^button 273 up$") == ["button 273 down", "button 273 up"]
        tap(pad, 3_000 * MS, (0, 300, 300), (1, 500, 300), (2, 700, 300))
        assert clicks(client, r"^button 274 up$") == ["button 274 down", "button 274 up"]

        # A long touch is no tap: the next tap is the first click the client sees.
        tap(pad, 4_000 * MS, (0, 500, 300), hold_ms=300)
        tap(pad, 5_000 * MS, (0, 400, 300), (1, 600, 300))
        assert clicks(client, r"^button 273 up$") == ["button 273 down", "button 273 up"]

        # A touch that travels is no tap either.
        pad.down(6_000 * MS, (0, 300, 300))
        pad.move(6_010 * MS, (0, 500, 300))
        pad.up(6_050 * MS, 0)
        tap(pad, 7_000 * MS, (0, 400, 300), (1, 600, 300))
        assert clicks(client, r"^button 273 up$") == ["button 273 down", "button 273 up"]

        # Physical clicks follow the finger count; tapping off leaves them working.
        reconfigure(s, "input *touchpad {\n tap = no\n}\n")
        tap(pad, 8_000 * MS, (0, 500, 300))
        pad.down(9_000 * MS, (0, 400, 300), (1, 600, 300))
        pad.send(9_010 * MS, (EV_KEY, BTN_LEFT, 1))
        assert clicks(client, r"^button 273 down$") == ["button 273 down"]
        pad.send(9_020 * MS, (EV_KEY, BTN_LEFT, 0))
        line(client.stderr, rb"^button 273 up$")


def touchpad_scroll():
    with devices("", MOUSE, PAD) as (s, client, fakes):
        pad = fakes["touchpad"]
        pointer_to_window(client, fakes["mouse"])

        # Two fingers moving down 4 mm scroll the page down by 32 px.
        pad.down(1_000 * MS, (0, 400, 300), (1, 600, 300))
        pad.move(1_010 * MS, (0, 400, 340), (1, 600, 340))
        line(client.stderr, rb"^axis_source finger$")
        line(client.stderr, rb"^axis vertical 32\.0$")
        pad.up(1_020 * MS, 0, 1)
        line(client.stderr, rb"^axis_stop vertical$")

        # Natural scrolling moves the content with the fingers.
        reconfigure(s, "input *touchpad {\n natural-scroll = yes\n}\n")
        pad.down(2_000 * MS, (0, 400, 300), (1, 600, 300))
        pad.move(2_010 * MS, (0, 440, 300), (1, 640, 300))
        line(client.stderr, rb"^axis horizontal -32\.0$")
        pad.up(2_020 * MS, 0, 1)
        line(client.stderr, rb"^axis_stop vertical$")

        # With scrolling off, two fingers do nothing but a tap still clicks.
        reconfigure(s, "input *touchpad {\n scroll-method = none\n}\n")
        pad.down(3_000 * MS, (0, 400, 300), (1, 600, 300))
        pad.move(3_010 * MS, (0, 400, 340), (1, 600, 340))
        pad.up(3_020 * MS, 0, 1)
        tap(pad, 4_000 * MS, (0, 400, 300), (1, 600, 300))
        lines = lines_until(client.stderr, r"^button 273 up$")
        assert not any(text.startswith("axis") for text in lines), lines

        # Edge scrolling: one finger on the right edge strip.
        reconfigure(s, "input *touchpad {\n scroll-method = edge\n}\n")
        pad.down(5_000 * MS, (0, 930, 300))
        pad.move(5_010 * MS, (0, 930, 330))
        line(client.stderr, rb"^axis vertical 24\.0$")
        pad.up(5_020 * MS, 0)
        line(client.stderr, rb"^axis_stop vertical$")


def touchpad_accel():
    def stride(client, pad, gap_ms, start_us):
        """Pixels per 2 mm step of one finger, steps `gap_ms` apart."""
        pad.down(start_us, (0, 100, 300))
        pad.move(start_us + gap_ms * MS, (0, 120, 300))
        first = motion(client)[0]
        pad.move(start_us + 2 * gap_ms * MS, (0, 140, 300))
        second = motion(client)[0]
        pad.up(start_us + 3 * gap_ms * MS, 0)

        return second - first

    with devices("input *touchpad {\n accel = flat\n}\n", MOUSE, PAD) as (s, client, fakes):
        pad = fakes["touchpad"]
        pointer_to_window(client, fakes["mouse"])

        # 2 mm at 15 px per millimetre.
        assert stride(client, pad, 10, 1_000 * MS) == 30
        assert stride(client, pad, 100, 2_000 * MS) == 30

        # Adaptive: slow strokes shrink, quick strokes grow.
        reconfigure(s, "input *touchpad {\n accel = adaptive\n}\n")
        assert 25 <= stride(client, pad, 100, 3_000 * MS) <= 27
        assert 45 <= stride(client, pad, 10, 4_000 * MS) <= 48


def touchpad_typing():
    with devices("", MOUSE, PAD, KEYBOARD) as (s, client, fakes):
        pad = fakes["touchpad"]
        pointer_to_window(client, fakes["mouse"])
        both = ("0", "1")

        # A tap right after a key press is a palm brushing the pad.
        fakes["keyboard"].send(1_000 * MS, (EV_KEY, KEY_A, 1))
        tap(pad, 1_100 * MS, (0, 500, 300))
        tap(pad, 1_300 * MS, (0, 400, 300), (1, 600, 300))
        tap(pad, 2_000 * MS, (0, 500, 300))
        assert clicks(client, r"^button 272 up$") == ["button 272 down", "button 272 up"], both

        # Typing protection can be switched off.
        reconfigure(s, "input *touchpad {\n disable-while-typing = no\n}\n")
        fakes["keyboard"].send(3_000 * MS, (EV_KEY, KEY_A, 1))
        tap(pad, 3_100 * MS, (0, 500, 300))
        assert clicks(client, r"^button 272 up$") == ["button 272 down", "button 272 up"]


def touchpad_palm():
    with devices("", MOUSE, PAD) as (s, client, fakes):
        pad = fakes["touchpad"]
        pointer_to_window(client, fakes["mouse"])

        # Contacts that start at the left or right border are palms.
        tap(pad, 1_000 * MS, (0, 20, 300))
        tap(pad, 1_200 * MS, (0, 980, 300))

        # A palm resting on the pad does not turn a tap into a two-finger tap.
        pad.down(2_000 * MS, (1, 20, 300))
        tap(pad, 2_010 * MS, (0, 500, 300))
        pad.up(2_100 * MS, 1)
        assert clicks(client, r"^button 272 up$") == ["button 272 down", "button 272 up"]


def touchpad_drag_and_areas():
    config = (
        "input *touchpad {\n accel = flat\n tap-drag = yes\n drag-lock = yes\n"
        " thumb-detection = yes\n click-method = button-areas\n}\n"
    )

    with devices(config, MOUSE, PAD) as (s, client, fakes):
        pad = fakes["touchpad"]
        pointer_to_window(client, fakes["mouse"])
        tap(pad, 1_000 * MS, (0, 500, 300))
        assert clicks(client, r"^button 272 up$") == ["button 272 down", "button 272 up"]
        pad.down(1_100 * MS, (0, 500, 300), (1, 660, 580))
        line(client.stderr, rb"^button 272 down$")
        pad.move(1_110 * MS, (0, 530, 300), (1, 750, 580))
        line(client.stderr, rb"^relative 45\.00 0\.00 45\.00 0\.00$")
        pad.up(1_120 * MS, 0)
        pad.down(1_400 * MS, (0, 530, 300))
        pad.move(1_410 * MS, (0, 555, 300))
        assert not clicks(client, r"^relative 37\.50 ")
        pad.up(1_420 * MS, 0)
        tap(pad, 1_600 * MS, (0, 550, 300))
        line(client.stderr, rb"^button 272 up$")

        pad.send(1_700 * MS, (EV_KEY, BTN_LEFT, 1))
        assert clicks(client, r"^button 273 down$") == ["button 273 down"]
        pad.send(1_710 * MS, (EV_KEY, BTN_LEFT, 0))
        line(client.stderr, rb"^button 273 up$")
        pad.up(1_720 * MS, 1)
        s.finish()


TOUCHPAD_FLOWS = (
    touchpad_tap,
    touchpad_drag_and_areas,
    touchpad_scroll,
    touchpad_accel,
    touchpad_typing,
    touchpad_palm,
)
