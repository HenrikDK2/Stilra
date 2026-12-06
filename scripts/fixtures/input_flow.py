"""Mouse settings from `input` blocks, applied live."""


from input_devices import EV_KEY

MOUSE = ("mouse", "Test Mouse")
SCREEN = ("touchscreen", "Test Screen")
TABLET = ("tablet", "Test Pen")
TABLET_PAD = ("tablet-pad", "Test Pad")
KEYBOARD = ("keyboard", "Test Keyboard")
KEY_Y, KEY_LEFT_SHIFT, KEY_SPACE, KEY_LEFT_META = 21, 42, 57, 125
KEY_Q, KEY_RIGHT_ALT = 16, 100

ABS_X, ABS_Y, ABS_PRESSURE = 0, 1, 0x18
BTN_0, BTN_TOOL_PEN, BTN_TOUCH, BTN_STYLUS = 0x100, 0x140, 0x14A, 0x14B


def next_layout(keyboard):
    keys = (KEY_LEFT_META, KEY_LEFT_SHIFT, KEY_SPACE)
    keyboard.send(
        2_000,
        *((EV_KEY, key, 1) for key in keys),
        *((EV_KEY, key, 0) for key in reversed(keys)),
    )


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
