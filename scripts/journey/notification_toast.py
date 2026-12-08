"""Exercise native toast action buttons: feedback, cursor and keyboard."""

from pointer_feedback import assert_cursor


def native_action(desktop, idle, frame, scale=1.15):
    def px(length):
        return round(length * scale)

    baseline = idle.pixel(0, 0)
    left = frame.width - px(332)
    bottom = max(y for y in range(px(18), px(200)) if frame.pixel(left + px(80), y) != baseline)
    x, y = left + px(64), bottom - px(26)
    bounds = (left + px(10), y - px(19), px(118), px(38))
    rest = frame.crop(*bounds)
    desktop.step("show shared button hover and press feedback")
    desktop.pointer(f"move {x} {y}")
    hover = desktop.region(bounds, lambda crop: crop.max_difference(rest) > 10)

    if scale == 1:
        # The cursor matcher compares against nominal-size theme images only.
        assert_cursor(desktop, x, y, "pointer", "hand2", "hand1")

    desktop.pointer("button left down")
    desktop.region(bounds, lambda crop: crop.max_difference(hover) > 5)
    desktop.pointer(f"move {left + px(6)} {y}", "button left up")
    desktop.golden(bounds, rest, tolerance=2)
    desktop.step("focus a toast action with Tab after a canceled drag")
    desktop.key("Tab")
    desktop.region(bounds, lambda crop: crop.max_difference(rest) > 40)
    desktop.key("Return")
