"""Mouse settings from `input` blocks, applied live."""

from pathlib import Path

from color_tuning_flow import reconfigure
from flow_session import line
from multi_output_flow import pointer
from input_devices import (
    BTN_LEFT,
    BTN_RIGHT,
    EV_ABS,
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
SCREEN = ("touchscreen", "Test Screen")
TABLET = ("tablet", "Test Pen")
TABLET_PAD = ("tablet-pad", "Test Pad")
KEYBOARD = ("keyboard", "Test Keyboard")
KEY_Y, KEY_LEFT_SHIFT, KEY_SPACE, KEY_LEFT_META = 21, 42, 57, 125
KEY_Q, KEY_RIGHT_ALT = 16, 100

ABS_X, ABS_Y, ABS_PRESSURE = 0, 1, 0x18
BTN_0, BTN_TOOL_PEN, BTN_TOUCH, BTN_STYLUS = 0x100, 0x140, 0x14A, 0x14B


def type_y(keyboard):
    keyboard.send(1_000, (EV_KEY, KEY_Y, 1), (EV_KEY, KEY_Y, 0))


def next_layout(keyboard):
    keys = (KEY_LEFT_META, KEY_LEFT_SHIFT, KEY_SPACE)
    keyboard.send(
        2_000,
        *((EV_KEY, key, 1) for key in keys),
        *((EV_KEY, key, 0) for key in reversed(keys)),
    )


def input_keyboard_layout():
    with devices("keyboard-layouts = us,de\n", KEYBOARD, window=False) as (s, _, fakes):
        client = s.client(31, "keyboard-layout")
        keyboard = fakes["keyboard"]
        type_y(keyboard)
        line(client.stderr, rb"^layout text y$")
        next_layout(keyboard)
        line(client.stderr, rb"^layout indicator 1 de$")
        type_y(keyboard)
        line(client.stderr, rb"^layout text z$")
        keyboard.send(
            3_000,
            (EV_KEY, KEY_RIGHT_ALT, 1),
            (EV_KEY, KEY_Q, 1),
            (EV_KEY, KEY_Q, 0),
            (EV_KEY, KEY_RIGHT_ALT, 0),
        )
        line(client.stderr, rb"^layout text @$")

        keymap = Path(__file__).resolve().parents[2] / "libs/platform/keymap/src/us-de.xkb"
        reconfigure(s, f"keyboard-keymap = {keymap}\nkeyboard-layouts = us,de\n")
        type_y(keyboard)
        line(client.stderr, rb"^layout text z$")
        next_layout(keyboard)
        line(client.stderr, rb"^layout indicator 0 us$")
        type_y(keyboard)
        line(client.stderr, rb"^layout text y$")
        reconfigure(s, "")
        line(client.stderr, rb"^layout indicator 0 none$")
        trace = s.finish()

    layouts = [row for row in trace if row[0] == "keyboard-layout"]
    assert layouts == [
        ["keyboard-layout", "0", "us"],
        ["keyboard-layout", "1", "de"],
        ["keyboard-layout", "0", "us"],
        ["keyboard-layout", "none"],
    ], layouts


def input_tablet():
    with devices("", TABLET, TABLET_PAD) as (s, client, fakes):
        pen, pad = fakes["tablet"], fakes["tablet-pad"]
        pen.send(
            1_000,
            (EV_KEY, BTN_TOOL_PEN, 1),
            (EV_ABS, ABS_X, 500),
            (EV_ABS, ABS_Y, 500),
        )
        line(client.stderr, rb"^tablet in$")
        line(client.stderr, rb"^tablet motion 160 120$")
        line(client.stderr, rb"^tablet frame$")
        line(client.stderr, rb"^pad enter$")

        pen.send(
            2_000,
            (EV_ABS, ABS_PRESSURE, 500),
            (EV_KEY, BTN_TOUCH, 1),
            (EV_KEY, BTN_STYLUS, 1),
        )
        line(client.stderr, rb"^tablet pressure 32768$")
        line(client.stderr, rb"^tablet down$")
        line(client.stderr, rb"^tablet button 331 Value\(Pressed\)$")
        line(client.stderr, rb"^tablet frame$")
        pad.send(3_000, (EV_KEY, BTN_0 + 1, 1), (EV_KEY, BTN_0 + 1, 0))
        line(client.stderr, rb"^pad button 1 Value\(Pressed\)$")
        line(client.stderr, rb"^pad button 1 Value\(Released\)$")

        pad.send(3_100, (EV_ABS, 0x08, 250), (EV_ABS, 0x03, 500))
        line(client.stderr, rb"^ring angle 90$")
        line(client.stderr, rb"^ring frame$")
        line(client.stderr, rb"^strip position 32768$")
        line(client.stderr, rb"^strip frame$")
        pad.send(3_200, (EV_ABS, 0x08, -1), (EV_ABS, 0x03, 0))
        line(client.stderr, rb"^ring stop$")
        line(client.stderr, rb"^strip stop$")

        pad.send(3_300, (EV_ABS, 0x28, 1), (EV_ABS, 0x08, 0))
        line(client.stderr, rb"^ring angle 0$")
        pad.send(3_400, (EV_ABS, 0x08, 0), (EV_ABS, 0x28, 0))
        line(client.stderr, rb"^ring stop$")

        pen.send(4_000, (EV_KEY, BTN_TOOL_PEN, 0))
        line(client.stderr, rb"^tablet up$")
        line(client.stderr, rb"^tablet button 331 Value\(Released\)$")
        line(client.stderr, rb"^tablet out$")
        line(client.stderr, rb"^tablet frame$")
        line(client.stderr, rb"^pad leave$")

        for index, (code, kind) in enumerate(
            ((0x141, "Eraser"), (0x144, "Airbrush"), (0x146, "Mouse"), (0x147, "Lens"))
        ):
            pen.send(5_000 + index, (EV_KEY, code, 1))
            line(client.stderr, rf"^tablet type Value\({kind}\)$".encode())
            line(client.stderr, rb"^tablet in$")
            line(client.stderr, rb"^tablet frame$")
            pen.send(5_100 + index, (EV_KEY, code, 0))
            line(client.stderr, rb"^tablet out$")

        s.finish()


def input_touchscreen():
    with devices("", SCREEN) as (s, client, fakes):
        screen = fakes["touchscreen"]
        screen.down(1_000, (0, 500, 500), (1, 250, 250))
        line(client.stderr, rb"^touch down 0 160 120$")
        line(client.stderr, rb"^touch down 1 80 60$")
        line(client.stderr, rb"^touch frame$")
        screen.move(2_000, (0, 750, 750))
        line(client.stderr, rb"^touch motion 0 239 179$")
        line(client.stderr, rb"^touch frame$")
        screen.up(3_000, 0)
        line(client.stderr, rb"^touch up 0$")
        line(client.stderr, rb"^touch frame$")
        screen.send(4_000, (0, 3, 0))
        line(client.stderr, rb"^touch cancel$")
        s.finish()


def input_touchscreen_output():
    config = "animations = off\ninput *screen {\n output = WM-2\n}\n"

    with devices(config, SCREEN, window=False, outputs=2) as (s, _, fakes):
        s.client(31)
        pointer(s, "move", 480, 120)
        right = s.client(63)
        s.send("Super+1")
        s.frame((0, 0, bytes([68, 164, 218])), (480, 120, 63))
        fakes["touchscreen"].down(1_000, (0, 500, 500))
        line(right.stderr, rb"entered")
        s.frame((320, 0, bytes([68, 164, 218])))
        s.finish()


def input_touchscreen_rotated():
    cases = (
        ("90", b"120 239", b"60 80"),
        ("180", b"239 120", b"80 179"),
        ("270", b"120 80", b"179 239"),
        ("flipped", b"239 120", b"80 60"),
    )

    for transform, down, move in cases:
        config = f"output WM-1 {{\n transform = {transform}\n}}\n"

        with devices(config, SCREEN) as (s, client, fakes):
            screen = fakes["touchscreen"]
            screen.down(1_000, (0, 250, 500))
            line(client.stderr, rb"^touch down 0 " + down + rb"$")
            screen.move(2_000, (0, 750, 250))
            line(client.stderr, rb"^touch motion 0 " + move + rb"$")
            screen.up(3_000, 0)
            line(client.stderr, rb"^touch up 0$")
            s.finish()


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

        # Half a detent, then a report carrying both wheel encodings.
        mouse.send(3_200, (EV_REL, 11, 60))
        line(client.stderr, rb"^axis vertical -5\.0$")
        mouse.send(3_400, (EV_REL, REL_WHEEL, 1), (EV_REL, 11, 120))
        line(client.stderr, rb"^axis vertical -10\.0$")

        reconfigure(s, "input *mouse {\n natural-scroll = yes\n}\n")
        mouse.send(4_000, (EV_REL, REL_WHEEL, 1))
        line(client.stderr, rb"^axis_source wheel$")
        line(client.stderr, rb"^axis vertical 10\.0$")


def input_absolute_mouse():
    with devices("", ("absolute-mouse", "Absolute Mouse")) as (_, client, fakes):
        mouse = fakes["absolute-mouse"]
        mouse.send(1_000, (EV_ABS, ABS_X, 400), (EV_ABS, ABS_Y, 500))
        line(client.stderr, rb"^enter$")
        mouse.send(2_000, (EV_ABS, ABS_X, 500))
        line(client.stderr, rb"^motion ")
        mouse.send(3_000, (EV_KEY, BTN_LEFT, 1))
        line(client.stderr, rb"^button 272 down$")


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


def input_relative_scaled():
    config = "output {\n scale = 2\n}\ninput *combo {\n speed = 1\n left-handed = yes\n}\n"

    with devices(config, ("keyboard-mouse", "Test Combo")) as (s, client, fakes):
        mouse = fakes["keyboard-mouse"]
        pointer_to_window(client, mouse)
        mouse.send(2_000, (EV_REL, REL_X, 3))
        line(client.stderr, rb"^relative 6\.00 0\.00 3\.00 0\.00$")
        before, _ = motion(client)
        mouse.send(3_000, (EV_REL, REL_X, 3))
        line(client.stderr, rb"^relative 6\.00 0\.00 3\.00 0\.00$")
        after, _ = motion(client)
        assert after - before == 6, (before, after)

        mouse.send(4_000, (EV_REL, REL_X, 200))
        line(client.stderr, rb"^relative 400\.00 0\.00 200\.00 0\.00$")
        motion(client)
        mouse.send(5_000, (EV_REL, REL_X, 3))
        line(client.stderr, rb"^relative 6\.00 0\.00 3\.00 0\.00$")
        mouse.send(6_000, (EV_KEY, BTN_LEFT, 1), (EV_KEY, BTN_LEFT, 0))
        line(client.stderr, rb"^button 273 down$")
        line(client.stderr, rb"^button 273 up$")
        type_y(mouse)
        trace = s.finish()
        assert ["key_in", "21:1"] in trace, trace


INPUT_FLOWS = (
    input_absolute_mouse,
    input_relative_scaled,
    input_accel,
    input_scroll,
    input_buttons,
    input_touchscreen,
    input_touchscreen_output,
    input_touchscreen_rotated,
    input_tablet,
    input_keyboard_layout,
)
