"""Check terminal borders while Super+Tab animates the layout."""

from contextlib import ExitStack

from visuals import OUTLINE, TEST_TIME_SCALE, config_edit, deadline, focused_bounds, outline
from window_tiling import FOOT, FOOT_MAP, client


def retile_outline(desktop):
    desktop.step("cycle layouts with Super+Tab and check the outline on moving terminal edges")
    layouts = """
layout equal {
 columns = 50% 50%
}
layout uneven {
 columns = 25% 75%
}
gaps {
 inner = 11
 outer = 11
}
"""
    background = "295caa"
    pixels_rgb = tuple(bytes.fromhex(background))
    stroke = 2  # Two logical pixels round to two physical pixels at scale 1.15.

    def checked_bounds(frame):
        bounds = focused_bounds(frame)
        assert bounds, "focused terminal lost its outline"
        left, top, right, bottom = bounds
        mid_x, mid_y = (left + right) // 2, (top + bottom) // 2
        edges = (
            (left, mid_y, 1, 0),
            (right, mid_y, -1, 0),
            (mid_x, top, 0, 1),
            (mid_x, bottom, 0, -1),
        )
        expected = [tuple(OUTLINE)] * stroke + [pixels_rgb]

        for x, y, dx, dy in edges:
            pixels = [frame.pixel(x + dx * i, y + dy * i) for i in range(stroke + 1)]
            assert pixels == expected, f"outline detached at {(x, y)} in {bounds}: {pixels}"

        perimeter = 2 * stroke * (right - left + bottom - top + 2 - 2 * stroke)
        assert frame.data.count(OUTLINE) == perimeter, f"incomplete or stale outline at {bounds}"

        return bounds

    def animate(config):
        return config.replace(
            "animations {\n enabled = no",
            f"animations {{\n enabled = yes\n retile = linear {480 * TEST_TIME_SCALE}ms",
        )

    with config_edit(desktop, lambda config: config + layouts), ExitStack() as stack:
        client(stack, desktop, FOOT, FOOT_MAP)
        args = [*FOOT, "-a", "journey-retile", "-o", f"colors-dark.background={background}", "cat"]
        client(stack, desktop, args, b"journey-retile")

        def both_mapped(frame):
            if bounds := focused_bounds(frame):
                left, top, right, bottom = bounds
                center = ((left + right) // 2, (top + bottom) // 2)

                return right - left < frame.width * 2 // 3 and frame.pixel(*center) == pixels_rgb

            return False

        with deadline("the colored terminal did not take focus in a two-window layout"):
            equal = focused_bounds(desktop.until_frame(both_mapped))

        uneven = outline(
            desktop,
            "Super+Tab did not change layout",
            lambda box: abs((box[2] - box[0]) - (equal[2] - equal[0])) > 100,
            trigger=lambda: desktop.key("Super+Tab"),
        )

        with config_edit(desktop, animate):
            for start, finish in ((uneven, equal), (equal, uneven)):
                moving = set()

                def check(frame):
                    bounds = checked_bounds(frame)

                    if bounds not in (start, finish):
                        moving.add(bounds)

                    return bounds == finish

                with deadline(f"Super+Tab did not finish retiling from {start} to {finish}"):
                    desktop.until_frame(check, trigger=lambda: desktop.key("Super+Tab"))

                assert len(moving) >= 2, f"missing intermediate layout frames: {moving}"
