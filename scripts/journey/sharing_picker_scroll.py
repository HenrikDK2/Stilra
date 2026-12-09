"""One wheel notch over the ScreenCast picker grid, measured frame by frame."""

import scroll_frames


def glide_notch(desktop, initial, caption, patch, scale):
    """Scroll one notch; the header and actions stay fixed. Returns the settled frame."""
    header = patch(initial, (410, 69, 160, 34))
    footer = patch(initial, (1126, 841, 90, 32))

    def second_row(frame):
        return next((y for y in range(400, 700) if caption(frame, 398, y)), None)

    desktop.pointer(f"move {round(552 * scale)} {round(298 * scale)}")
    positions = scroll_frames.trace(desktop, second_row, lambda: desktop.pointer("scroll down"))
    scroll_frames.check_glide(
        "portal-picker",
        [second_row(initial), *positions],
        travel=72,
        direction=-1,
        tolerance=2,
        animated=desktop.env.get("WM_TEST_ANIMATIONS") != "off",
    )
    scroll_frames.assert_idle(desktop, "portal-picker")
    scrolled = desktop.until_frame(lambda _: True)
    assert patch(scrolled, (410, 69, 160, 34)).max_difference(header) <= 2
    assert patch(scrolled, (1126, 841, 90, 32)).max_difference(footer) <= 2
    scroll_frames.shot(desktop, "sc2-picker-wheel-settled")

    return scrolled
