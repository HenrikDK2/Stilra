"""Check terminal borders while Super+Tab animates the layout."""

from contextlib import ExitStack

from visuals import (
    OUTLINE,
    TEST_TIME_SCALE,
    config_edit,
    deadline,
    focused_bounds,
    outline,
)
from window_tiling import FOOT, FOOT_MAP, client


def retile_backdrop(desktop):
    desktop.step("swap and retile patterned windows beneath blurred Alacritty")

    def animate(config):
        return config.replace(
            "animations {\n enabled = no",
            f"animations {{\n enabled = yes\n open = off\n close = off\n focus = off\n"
            f" retile = linear {480 * TEST_TIME_SCALE}ms",
        )

    effects = """
app journey-glass {
 floating = yes
 opacity = 75%
 blur = 28
}
layout equal {
 columns = 1 1
}
layout uneven {
 columns = 1 3
}
"""

    with config_edit(desktop, lambda config: config + effects), ExitStack() as stack:
        client(
            stack, desktop, ["alacritty", "--class", "journey-glass", "-e", "cat"], b"journey-glass"
        )
        terminal = outline(desktop, "Alacritty did not settle", lambda box: box[2] - box[0] > 300)
        left, top, right, bottom = terminal
        x, y = (left + right) // 2, (top + bottom) // 2
        probe = (x - 120, y - 10, 240, 20)
        clear = desktop.until_frame(lambda frame: focused_bounds(frame) == terminal)
        reference = clear.crop(*probe)
        exposed_y = top - 30

        with ExitStack() as tiles:
            for name, color in (("red", "da331c"), ("green", "29cb32")):
                args = [
                    *FOOT,
                    "-a",
                    f"journey-{name}",
                    "-o",
                    f"colors-dark.background={color}",
                    "sh",
                    "-c",
                    "printf '\\033[7m %s \\033[0m\\n' '##### ##### #####'; exec cat",
                ]
                client(tiles, desktop, args, f"journey-{name}".encode())

            equal = outline(
                desktop,
                "patterned terminals did not tile",
                lambda box: clear.width * 4 // 10 < box[2] - box[0] < clear.width * 6 // 10,
            )
            uneven = outline(
                desktop,
                "patterned terminals did not change layout",
                lambda box: box != equal,
                trigger=lambda: desktop.key("Super+Tab"),
            )

            def at_uneven(frame):
                return (
                    focused_bounds(frame) == uneven
                    and frame.crop(*probe).max_difference(reference) > 20
                )

            with deadline("uneven layout never showed through Alacritty"):
                unanimated = desktop.until_frame(at_uneven)

            outline(
                desktop,
                "patterned terminals did not return to equal tiles",
                lambda box: box == equal,
                trigger=lambda: desktop.key("Super+Tab"),
            )

            strip = (x - 120, exposed_y, 240, 1)
            settled_strip = unanimated.crop(*strip).data
            colors = (bytes.fromhex("da331c"), bytes.fromhex("29cb32"))
            stale_colors = []

            def observe_swap(frame):
                if desktop.env["STILRA_HEADLESS_RENDERER"] == "vulkan":
                    for column in range(left + 80, right - 80, 48):
                        exposed = frame.crop(column - 56, exposed_y, 113, 1).data

                        for color in colors:
                            if exposed == color * 113:
                                red, green, _ = frame.pixel(column, y)

                                if (red - green) * (color[0] - color[1]) <= 0:
                                    stale_colors.append((tuple(color), (red, green)))

                return focused_bounds(frame) == uneven and frame.crop(*strip).data == settled_strip

            def burst():
                desktop.key("Super+Shift+Right", "Super+Shift+Left", "Super+Tab", "Super+Tab")
                desktop.pointer(f"move {x} {y}", f"move {equal[0] + 30} {top - 30}")
                desktop.key("Super+Tab")

            with config_edit(desktop, animate), deadline("patterned terminals did not settle"):
                animated = desktop.until_frame(observe_swap, trigger=burst)

            difference = animated.crop(*probe).max_difference(unanimated.crop(*probe))
            assert difference <= 2, f"settled retile left a stale backdrop (delta {difference})"

            assert not stale_colors, f"blur sampled the wrong moving tile: {stale_colors[:3]}"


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

        for x, y, dx, dy in edges:
            pixels = [frame.pixel(x + dx * i, y + dy * i) for i in range(stroke + 1)]
            expected = [tuple(OUTLINE)] * stroke + [pixels_rgb]
            assert pixels == expected, f"outline detached at {(x, y)} in {bounds}: {pixels}"

        width, height = right - left + 1, bottom - top + 1
        ring = 2 * stroke * (width + height) - 4 * stroke * stroke
        assert frame.data.count(OUTLINE) == ring, f"missing or stale outline at {bounds}"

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
