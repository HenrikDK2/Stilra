"""Verify keyboard focus moves and text input across real Wayland clients."""

from contextlib import ExitStack
import time

from files_cases import click
from layout_flow import FOCUS
from visuals import (
    BLUE,
    DIVIDER,
    OUTLINE,
    TIMEOUT_SCALE,
    config_edit,
    deadline,
    desktop_color,
    first_map,
    assert_outline,
    has_outline,
    missing_sides,
    window_outline,
    focused_bounds,
    outline,
    outline_bounds,
)
from window_tiling import FOOT, FOOT_MAP, client


def focus_pixels(desktop):
    desktop.step("switch focus between two distinct terminal tiles without changing their content")
    colors = ("ad352b", "295caa")
    rgb = [tuple(bytes.fromhex(color)) for color in colors]

    def check(bounds, points, expected, trigger=None):
        with deadline(f"terminal did not take focus at {bounds}"):
            frame = desktop.until_frame(
                lambda frame: focused_bounds(frame) == bounds, trigger=trigger
            )

        actual = [frame.pixel(*point) for point in points]
        assert actual == expected, f"focus at {bounds}: pixels {actual}, expected {expected}"

    with ExitStack() as stack:
        for color in colors:
            app = f"journey-focus-{color}"
            client(
                stack,
                desktop,
                [*FOOT, "-a", app, "-o", f"colors-dark.background={color}"],
                app.encode(),
            )

        blue_tile = outline(
            desktop, "blue terminal did not tile", lambda box: box[2] - box[0] < 1100
        )
        framed = desktop.until_frame(lambda frame: focused_bounds(frame) == blue_tile)
        assert outline_bounds(framed, OUTLINE) == blue_tile
        assert_outline(framed, blue_tile, OUTLINE)
        red_tile = outline(
            desktop,
            "red terminal did not take focus",
            lambda box: box != blue_tile,
            trigger=lambda: desktop.key("Super+Right"),
        )
        framed = desktop.until_frame(lambda frame: focused_bounds(frame) == red_tile)
        assert_outline(framed, red_tile, OUTLINE)
        assert_outline(framed, blue_tile, DIVIDER)
        points = [((box[0] + box[2]) // 2, (box[1] + box[3]) // 2) for box in (red_tile, blue_tile)]
        check(blue_tile, points, rgb, lambda: desktop.key("Super+Left"))
        check(red_tile, points, rgb, lambda: desktop.key("Super+Right"))

        desktop.step("raise overlapping terminals by hovering their exposed sides")
        desktop.key("Super+t")
        red_float = outline(
            desktop,
            "red terminal did not settle at its floating size",
            lambda box: box[2] - box[0] < 800,
        )
        framed = desktop.until_frame(lambda frame: focused_bounds(frame) == red_float)
        assert outline_bounds(framed, OUTLINE) == red_float
        assert_outline(framed, red_float, OUTLINE)
        desktop.key("down:code56", "Tab", "up:code56")
        outline(desktop, "blue terminal did not take focus", lambda box: box != red_float)
        desktop.key("Super+t")
        blue_centered = outline(
            desktop,
            "blue terminal did not settle at its floating size",
            lambda box: box[2] - box[0] == red_float[2] - red_float[0],
        )
        desktop.key("Super+Shift+Right")
        blue_float = outline(
            desktop, "blue terminal did not move", lambda box: box[0] > blue_centered[0]
        )

        y = (red_float[1] + red_float[3]) // 2
        red_side = (red_float[0] + 20, y)
        blue_side = (blue_float[2] - 20, y)
        overlap = ((blue_float[0] + red_float[2]) // 2, y)
        assert red_side[0] < blue_float[0] + 2 < overlap[0] < red_float[2] - 2 < blue_side[0], (
            red_float,
            blue_float,
            red_side,
            overlap,
            blue_side,
        )
        points = [red_side, overlap, blue_side]
        check(blue_float, points, [rgb[0], rgb[1], rgb[1]])
        check(
            red_float,
            points,
            [rgb[0], rgb[0], rgb[1]],
            lambda: desktop.pointer(f"move {red_side[0]} {y}"),
        )
        check(
            blue_float,
            points,
            [rgb[0], rgb[1], rgb[1]],
            lambda: desktop.pointer(f"move {blue_side[0]} {y}"),
        )
        desktop.step("cycle the same floating terminals with Alt+Tab")
        cycle = lambda: desktop.key("down:code56", "Tab", "up:code56")
        check(red_float, points, [rgb[0], rgb[0], rgb[1]], cycle)
        check(blue_float, points, [rgb[0], rgb[1], rgb[1]], cycle)
        check(red_float, points, [rgb[0], rgb[0], BLUE], lambda: desktop.key("Super+d"))


def dock_reflow(desktop, dock_x, dock_y):
    desktop.step("hover minimized GTK while a trailing dock tile disappears")
    trailing_y = dock_y + 55  # One 48 logical pixel dock row at scale 1.15.

    def trailing_tile(frame):
        return frame.pixel(3, trailing_y) != frame.pixel(6, trailing_y)

    with ExitStack() as stack:
        client(stack, desktop, [*FOOT, "-a", "journey-dock-reflow"], b"journey-dock-reflow")

        with deadline("trailing Foot tile did not appear"):
            desktop.until_frame(trailing_tile)

        # The input roundtrip orders pointer entry before closing the Foot window.
        desktop.pointer(f"move {dock_x} {dock_y}")

    with deadline("trailing Foot tile did not disappear"):
        desktop.until_frame(lambda frame: not trailing_tile(frame))


def accent_outline(desktop):
    def expect_outline(color):
        def matches(frame):
            # The panel also uses the accent, so locate the window by its top stroke.
            bounds = window_outline(frame, color)
            seen.append((bounds, bounds and missing_sides(frame, bounds, color)))

            return has_outline(frame, bounds, color)

        seen = []

        try:
            with deadline(f"focused foot outline did not match accent #{color.hex()}"):
                desktop.until_frame(matches)
        except AssertionError as error:
            raise AssertionError(f"{error}; last frames {seen[-3:]}") from error

    desktop.step("match the default focused foot outline to the primary accent")

    with ExitStack() as stack:
        client(stack, desktop, FOOT, FOOT_MAP)
        expect_outline(FOCUS)

        custom = bytes.fromhex("22bd91")
        desktop.step("reload only the accent and check the focused outline changes")

        def custom_accent(config):
            setting = f"    accent = #{custom.hex()}\n"

            if "theme {" in config:
                return config.replace("theme {\n", "theme {\n" + setting, 1)

            return config + "\ntheme {\n" + setting + "}\n"

        with config_edit(desktop, custom_accent):
            expect_outline(custom)

        expect_outline(FOCUS)

    with deadline("closing foot did not reveal the desktop"):
        desktop_color(desktop, BLUE)


def minimize_windows(desktop, foot_tile):
    dock_x, dock_y = 36, 229  # Center of the third tile at scale 1.15.

    def dock_marker(frame):
        return frame.pixel(3, dock_y)

    for backend in ("wayland", "x11"):
        desktop.step(f"minimize a GTK {backend} window and restore its tile from the dock")
        command = f"env GDK_BACKEND={backend} GSK_RENDERER=cairo GTK_A11Y=none journey-minimize"

        with config_edit(
            desktop, lambda config: config.replace("terminal = alacritty", f"terminal = {command}")
        ):
            started = time.monotonic_ns()
            desktop.key("Super+Return")

            if backend == "wayland":
                with deadline("GTK Wayland did not map"):
                    first_map(desktop, rb"(?i:minimize)", started)

            tile = outline(desktop, "GTK window did not tile", lambda box: box != foot_tile)

            with deadline("GTK dock indicator did not show focus"):
                active = desktop.until_frame(
                    lambda frame: dock_marker(frame) != frame.pixel(6, dock_y)
                )

            x = (tile[0] + tile[2]) // 2
            y = (tile[1] + tile[3]) // 2
            click(desktop, x, y)
            outline(desktop, f"GTK {backend} did not minimize", lambda box: box == foot_tile)

            with deadline("GTK dock indicator did not become hollow"):
                desktop.until_frame(
                    lambda frame: (
                        dock_marker(frame) != dock_marker(active)
                        and dock_marker(frame) == frame.pixel(6, dock_y)
                        and frame.pixel(1, dock_y) != frame.pixel(6, dock_y)
                    )
                )

            restore = lambda: click(desktop, dock_x, dock_y)

            if backend == "wayland":
                dock_reflow(desktop, dock_x, dock_y)
                restore = lambda: desktop.pointer("button left down", "button left up")

            outline(
                desktop,
                "dock did not restore GTK to its tile",
                lambda box: box == tile,
                trigger=restore,
            )

            if backend == "wayland":
                desktop.step("minimize the GTK window from its dock menu")
                menu_area = (90, 155, 210, 160)
                before = desktop.until_frame(lambda _: True).crop(*menu_area)

                with deadline("dock menu did not open"):
                    desktop.until_frame(
                        lambda frame: frame.crop(*menu_area).max_difference(before) > 20,
                        trigger=lambda: click(desktop, dock_x, dock_y, "right"),
                    )

                # With no desktop entry, the first enabled action is the window title.
                minimize = lambda: desktop.key("Down", "Return")
            else:
                minimize = lambda: click(desktop, x, y)

            outline(
                desktop,
                "GTK did not minimize again",
                lambda box: box == foot_tile,
                trigger=minimize,
            )
            outline(
                desktop,
                "Alt+Tab did not restore GTK to its tile",
                lambda box: box == tile,
                trigger=lambda: desktop.key("down:code56", "Tab", "up:code56"),
            )
            desktop.key("Super+d")
            outline(desktop, "foot did not retile after close", lambda box: box == foot_tile)


def float_and_retile(desktop, app, tile):
    desktop.key("Super+t")
    outline(desktop, f"{app} did not float", lambda box: box != tile)
    desktop.key("Super+t")
    outline(desktop, f"{app} did not retile", lambda box: box == tile)


def keyboard_focus(desktop):
    desktop.step("tile and float GTK4 and Qt6 clients with foot")
    width, height = map(int, desktop.env["WM_BENCH_SIZE"].split("x"))

    with ExitStack() as stack:
        gtk = client(
            stack,
            desktop,
            ["zenity", "--text-info", "--editable", "--filename=/etc/os-release"],
            rb"(?i:zenity)",
        )
        gtk_tile = outline(desktop, "GTK4 did not tile", lambda box: box[2] - box[0] < width * 0.68)
        float_and_retile(desktop, "GTK4", gtk_tile)
        qt = client(stack, desktop, ["kdialog", "--inputbox", "Journey Qt6"], b"kdialog")
        left = outline(
            desktop, "Qt6 has no left tile", lambda box: box[0] < 250 and box[2] < width * 0.68
        )
        float_and_retile(desktop, "Qt6", left)

        desktop.step("move keyboard focus left, right, up and down between real windows")
        desktop.key("Super+Right")
        upper = outline(
            desktop, "right did not focus the upper stack", lambda box: box[0] > width * 0.44
        )
        vertical = "Down" if upper[3] < height * 0.74 else "Up"
        desktop.key("Super+" + vertical)
        lower = outline(
            desktop,
            f"{vertical} did not focus the other stack tile",
            lambda box: box[0] > width * 0.44 and abs(box[1] - upper[1]) > 200,
        )
        desktop.key("Super+" + ("Up" if vertical == "Down" else "Down"))
        outline(desktop, "reverse vertical focus did not restore tile", lambda box: box == upper)
        desktop.key("Super+Left")
        outline(desktop, "left did not focus the master tile", lambda box: box == left)
        desktop.key("Super+Shift+Right")
        outline(
            desktop,
            "swap right did not move the focused Qt6 window into the stack",
            lambda box: box in (upper, lower),
        )
        desktop.key("Super+Tab")
        tiles = (left, upper, lower)
        outline(desktop, "layout next kept the previous tile", lambda box: box not in tiles)
        desktop.key("Super+Shift+Tab")
        outline(desktop, "layout prev did not restore master-stack", lambda box: box in tiles[1:])
        desktop.key("Super+d")
        qt.wait(timeout=4 * TIMEOUT_SCALE)
        assert gtk.poll() is None, "Close targeted the GTK4 window instead of Qt6"


def danish_text(desktop):
    def center(frame):
        return frame.pixel(frame.width // 2, frame.height // 2)

    with ExitStack() as stack:
        foot = client(
            stack,
            desktop,
            [*FOOT, "sh", "-c", 'IFS= read -r line; [ "$line" = "æ ø å" ]'],
            FOOT_MAP,
        )

        with deadline("foot did not draw after mapping"):
            desktop.until_frame(lambda frame: center(frame) != BLUE)

        desktop.key("code39", "space", "code40", "space", "code26", "Return")
        assert foot.wait(timeout=4 * TIMEOUT_SCALE) == 0, "Foot did not receive æ ø å"

    with deadline("closing foot did not reveal the center of the desktop"):
        desktop.until_frame(lambda frame: center(frame) == BLUE)
