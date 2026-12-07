"""Verify workspace overview composition and interaction with real app buffers."""

import re
from contextlib import ExitStack
from pathlib import Path

from drag_cadence import held_drag, pointer_input
from visuals import BLUE, config_edit, deadline, focused_bounds, outline, replace_wallpaper
from window_tiling import FOOT, FOOT_MAP, client


FOCUS = (247, 181, 74)
RED = (123, 32, 54)
GREEN = (22, 105, 74)
PANEL = (0, 0, 75, 255)
WINDOW_EDGE = (76, 80, 20, 220)
GTK = ["env", "GDK_BACKEND=wayland", "GSK_RENDERER=cairo", "GTK_A11Y=none", "journey-minimize"]


def card(index):
    return 168 + index % 5 * 320, 332 + index // 5 * 216


def selected(frame, index):
    x, y = card(index)
    return frame.pixel(x + 152, y) == FOCUS


def miniature(frame, index, point):
    x, y = card(index)
    return frame.pixel(x + 8 + point[0] * 288 // 1920, y + 8 + point[1] * 162 // 1080)


def color_distance(first, second):
    return max(abs(a - b) for a, b in zip(first, second, strict=True))


def contrast(frame, rect):
    x, y, width, height = rect
    result = 0

    for row in range(y, y + height, 3):
        pixels = frame.row(row)[x * 3 : (x + width) * 3]
        result += sum(abs(a - b) for a, b in zip(pixels, pixels[3:]))

    return result


def tab(send):
    send("key 15 down")
    send("key 15 up")


def open_from(send):
    send("move 120 275")
    send("key 42 down")
    tab(send)


def install_wallpaper(config):
    wallpaper = Path(__file__).resolve().parents[1] / "fixtures/demo-wallpaper.png"
    config = replace_wallpaper(config, f"path = {wallpaper}\nmode = fill")

    return config.replace("animations {\n enabled = no", "animations {\n enabled = yes")


def existing_config(config):
    config = re.sub(r"(?im)^[ \t]*Shift\+Tab[ \t]*=[^\n]*\n", "", config)

    if not re.search(r"(?m)^keybinds\s*\{", config):
        config += "\nkeybinds {\n Mod+Shift+Tab = layout prev\n}\n"

    return install_wallpaper(config)


def carry_workspace_move(desktop):
    with ExitStack() as stack:
        desktop.key("Super+5")
        stack.callback(desktop.key, "Super+1")
        client(stack, desktop, GTK, rb"(?i:minimize)")

        for modifier, source, target in ((False, 5, 6), (True, 7, 8)):
            path = "Super+left" if modifier else "GTK title bar"
            desktop.step(f"carry a {path} move across workspaces and release")
            bounds = outline(desktop, "GTK window did not appear before its move")
            x = (bounds[0] + bounds[2]) // 2
            y = (bounds[1] + bounds[3]) // 2 if modifier else bounds[1] + 24

            with held_drag(desktop, "left", (x, y), modifier=modifier) as send:
                send(f"move {x + 42} {y + 28}")
                before = outline(
                    desktop,
                    f"{path} did not move GTK",
                    lambda box: box != bounds and box[2] - box[0] < 1300,
                )
                desktop.key(f"Super+{target}")
                send(f"move {x + 66} {y + 42}")
                moved = (before[0] + 24, before[1] + 14, before[2] + 24, before[3] + 14)
                outline(
                    desktop,
                    f"{path} lost its offset or grab during switch",
                    lambda box: box == moved,
                )

                send("key 42 down")
                send("key 15 down")
                send("key 15 up")
                send("key 42 up")
                send(f"move {x + 80} {y + 51}")
                moved = (moved[0] + 14, moved[1] + 9, moved[2] + 14, moved[3] + 9)
                outline(
                    desktop,
                    f"{path} lost its offset or grab during Shift+Tab",
                    lambda box: box == moved,
                )

            desktop.pointer(f"move {x + 97} {y + 66}")

            with deadline(f"{path} left a copy on the source workspace"):
                desktop.until_frame(
                    lambda frame: focused_bounds(frame) is None,
                    trigger=lambda: desktop.key(f"Super+{source}"),
                )

            outline(
                desktop,
                f"{path} kept moving after button release",
                lambda box: box == moved,
                trigger=lambda: desktop.key(f"Super+{target + 1}"),
            )


def workspace_overview(desktop):
    desktop.step("open Shift+Tab with an existing config that omits the shortcut")
    desktop.step("show real wallpaper, panel and ten aspect-fit workspace scenes")

    with config_edit(desktop, existing_config), ExitStack() as stack:
        stack.callback(desktop.key, "Super+1")
        desktop.key("Super+2")
        client(stack, desktop, [*FOOT, "-o", "colors-dark.background=16694a"], FOOT_MAP)
        client(stack, desktop, [*FOOT, "-o", "colors-dark.background=7b2036"], FOOT_MAP)
        desktop.key("Super+t")
        left, top, right, bottom = outline(
            desktop,
            "foreground Foot did not float",
            lambda box: box[2] - box[0] < 1300,
        )
        front = ((left + right) // 2, (top + bottom) // 2 + 40)
        back = (240, 680)
        empty = (1000, 680)
        desktop.key("Super+3")
        client(stack, desktop, GTK, rb"(?i:minimize)")
        target = (83, 0, 1919, 1079)
        outline(desktop, "real GTK application did not cover its tile", lambda box: box == target)
        gtk_sharp = desktop.until_frame(lambda frame: focused_bounds(frame) == target)
        desktop.key("Super+2")

        with deadline("overlapping terminals did not show their two colors"):
            sharp = desktop.until_frame(
                lambda frame: frame.pixel(*front) == RED and frame.pixel(*back) == GREEN,
            )

        panel_edge = contrast(gtk_sharp, PANEL)
        window_edge = contrast(sharp, WINDOW_EDGE)
        gtk_edge = contrast(gtk_sharp, WINDOW_EDGE)
        assert panel_edge > 0 and window_edge > 0 and gtk_edge > 0

        with pointer_input(desktop) as send:
            opened = None

            def sharp_cards(frame):
                nonlocal opened
                x, y = card(2)
                ring = frame.pixel(x + 152, y)
                panel = contrast(frame, PANEL)
                window = contrast(frame, WINDOW_EDGE)
                foremost = miniature(frame, 1, front)
                underneath = miniature(frame, 1, back)
                opened = (ring, panel, window, foremost, underneath)

                return (
                    ring == FOCUS
                    and panel < panel_edge * 0.8
                    and window < gtk_edge * 0.8
                    and color_distance(foremost, RED) <= 2
                    and color_distance(underneath, GREEN) <= 2
                )

            try:
                with deadline("panel and windows did not blur with an open overview"):
                    overview = desktop.until_frame(sharp_cards, trigger=lambda: open_from(send))
            except AssertionError as error:
                raise AssertionError(
                    f"{error}; sharp {(panel_edge, gtk_edge)}, saw {opened}"
                ) from error

            assert miniature(overview, 2, front) != miniature(overview, 9, front)
            assert miniature(overview, 9, empty) != BLUE
            neutral_left, neutral_top = card(0)
            neutral = overview.pixel(neutral_left + 152, neutral_top)

            for index in range(10):
                left, top = card(index)
                expected = FOCUS if index == 2 else neutral
                assert color_distance(overview.pixel(left + 152, top), expected) <= 2

            desktop.step("cycle to the empty workspace, cancel, and clear the whole desktop")

            with deadline("Tab did not select the next workspace"):
                desktop.until_frame(lambda frame: selected(frame, 3), trigger=lambda: tab(send))

            def cancel():
                send("key 1 down")
                send("key 1 up")
                send("key 42 up")

            with deadline("Escape did not restore both sharp windows and the sharp panel"):
                desktop.until_frame(
                    lambda frame: (
                        frame.pixel(*front) == RED
                        and frame.pixel(*back) == GREEN
                        and contrast(frame, PANEL) > panel_edge * 0.9
                        and contrast(frame, WINDOW_EDGE) > window_edge * 0.9
                    ),
                    trigger=cancel,
                )

            desktop.step("release Shift during the opening fade and clear the whole desktop")

            focus_x, focus_y = card(2)
            focus_point = (focus_x + 152, focus_y)

            with deadline("Shift+Tab showed no intermediate opening frame"):
                desktop.until_frame(
                    lambda frame: (
                        frame.pixel(*focus_point) != sharp.pixel(*focus_point)
                        and not selected(frame, 2)
                        and contrast(frame, PANEL) < panel_edge * 0.98
                    ),
                    trigger=lambda: open_from(send),
                )

            after_release = None

            def sharp_gtk(frame):
                nonlocal after_release
                after_release = (
                    contrast(frame, PANEL),
                    contrast(frame, WINDOW_EDGE),
                    frame.pixel(*focus_point),
                    focused_bounds(frame),
                )
                panel, window, center, bounds = after_release

                return (
                    panel > panel_edge * 0.95
                    and window > gtk_edge * 0.90
                    and center != FOCUS
                    and bounds == target
                )

            try:
                with deadline("Shift release did not restore both sharp GTK and panel pixels"):
                    desktop.until_frame(sharp_gtk, trigger=lambda: send("key 42 up"))
            except AssertionError as error:
                expected = (panel_edge, gtk_edge, gtk_sharp.pixel(*focus_point), target)
                raise AssertionError(
                    f"{error}; expected {expected}, saw {after_release}"
                ) from error

            desktop.step("hover, press, leave and click overview cards")

            with deadline("overview did not reopen on an empty workspace"):
                desktop.until_frame(
                    lambda frame: selected(frame, 3),
                    trigger=lambda: open_from(send),
                )

            left, top = card(1)
            edge = (left + 152, top)
            body = (left + 30, top + 178)
            neighbor = (neutral_left + 152, neutral_top)

            with deadline("mouseover did not change the enabled card"):
                hovered = desktop.until_frame(
                    lambda frame: color_distance(frame.pixel(*edge), (182, 188, 200)) <= 2,
                    trigger=lambda: send(f"move {left + 152} {top + 172}"),
                )

            with deadline("press did not change the enabled card"):
                desktop.until_frame(
                    lambda frame: color_distance(frame.pixel(*body), hovered.pixel(*body)) > 3,
                    trigger=lambda: send("button left down"),
                )

            def release_outside():
                send("move 120 275")
                send("button left up")

            with deadline("released outside a card unexpectedly switched workspace"):
                desktop.until_frame(
                    lambda frame: (
                        selected(frame, 3)
                        and color_distance(frame.pixel(*edge), frame.pixel(*neighbor)) <= 2
                    ),
                    trigger=release_outside,
                )

            def click():
                send(f"move {left + 152} {top + 172}")
                send("button left down")
                send("button left up")

            with deadline("card click did not switch to the two stacked terminals"):
                desktop.until_frame(
                    lambda frame: frame.pixel(*front) == RED and frame.pixel(*back) == GREEN,
                    trigger=click,
                )

            send("key 42 up")
