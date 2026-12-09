"""One wheel notch over the ScreenCast picker grid, measured frame by frame."""

import scroll_frames


def glide_notch(desktop, initial, caption, patch, scale):
    """Scroll one notch; the header and actions stay fixed. Returns the settled frame."""
    header = patch(initial, (410, 69, 160, 34))
    footer = patch(initial, (1126, 841, 90, 32))

    def bright(frame, y):
        pixels = patch(frame, (406, y, 80, 1)).data

        return any(min(pixels[i : i + 3]) > 155 for i in range(0, len(pixels), 3))

    def label(frame, y):
        # Caption glyphs are a solid band of bright rows; text inside a painted thumbnail is thin
        # lines with gaps, so previews arriving mid-glide cannot be mistaken for the caption.
        return caption(frame, 398, y) and all(bright(frame, y + dy) for dy in range(2, 8))

    def second_row(frame):
        return next((y for y in range(400, 700) if label(frame, y)), None)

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
    # The filter field was focused above, so its caret keeps blinking; nothing else may repaint.
    caret = (round(1000 * scale), round(120 * scale), round(190 * scale), round(40 * scale))
    scroll_frames.assert_idle(desktop, "portal-picker", ignore=caret)
    scrolled = desktop.until_frame(lambda _: True)
    assert patch(scrolled, (410, 69, 160, 34)).max_difference(header) <= 2
    assert patch(scrolled, (1126, 841, 90, 32)).max_difference(footer) <= 2
    scroll_frames.shot(desktop, "sc2-picker-wheel-settled")

    return scrolled
