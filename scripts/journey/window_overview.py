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


def card(index, count=3):
    return (1920 - count * 480 - (count - 1) * 16) // 2 + index * 496, 390


def selected(frame, index, count=3):
    x, y = card(index, count)
    return frame.pixel(x + 240, y) == FOCUS


def miniature(frame, index, point):
    x, y = card(index)
    return frame.pixel(x + 8 + point[0] * 464 // 1920, y + 8 + point[1] * 261 // 1080)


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


def empty_workspace_overview(desktop):
    desktop.step("keep the empty desktop and rail responsive with Shift+Tab held")
    active = (245, 165, 36)

    with deadline("the numbered shortcut did not select empty workspace 8"):
        desktop.until_frame(
            lambda frame: frame.pixel(26, 60) == active, trigger=lambda: desktop.key("Super+8")
        )

    with pointer_input(desktop) as send:

        def switch_from_rail():
            open_from(send)
            send("move 41 28")
            send("button left down")
            send("button left up")
            send("move 120 275")

        with deadline("empty overview intercepted the rail click"):
            desktop.until_frame(
                lambda frame: frame.pixel(26, 28) == active, trigger=switch_from_rail
            )

        send("key 42 up")
        send("button left down")
        send("button left up")


def changing_workspaces(desktop, stack, gtk, target, neutral):
    desktop.step("send the only window from workspace 7 to workspace 10")
    desktop.key("Super+7", "Super+Shift+0")
    outline(
        desktop,
        "number 0 did not reach the moved window",
        lambda box: box == target,
        trigger=lambda: desktop.key("Super+0"),
    )
    desktop.key("Super+2")

    with pointer_input(desktop) as send:
        with deadline("overview did not skip from workspace 2 to workspace 10"):
            desktop.until_frame(lambda frame: selected(frame, 2), trigger=lambda: open_from(send))

        desktop.step("close the last window while a card press is held")
        send("move 1050 665")
        send("button left down")

        def unmap():
            gtk.terminate()
            gtk.wait(timeout=4)

        left, top = card(0, 2)

        with deadline("overview did not remove the vacated workspace"):
            desktop.until_frame(
                lambda frame: color_distance(frame.pixel(left + 240, top), neutral) <= 2,
                trigger=unmap,
            )

        send("button left up")
        send("move 120 275")
        desktop.step("add the first window to the selected workspace while overview stays open")
        client(stack, desktop, GTK, rb"(?i:minimize)")

        with deadline("overview did not restore the occupied card and its highlight"):
            desktop.until_frame(lambda frame: selected(frame, 2))

        outline(
            desktop,
            "release did not focus the window on workspace 10",
            lambda box: box == target,
            trigger=lambda: send("key 42 up"),
        )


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

                if desktop.env["WM_BENCH_SIZE"] == "1920x1080":
                    with deadline("carry overview did not highlight the occupied destination"):
                        desktop.until_frame(
                            lambda frame: selected(frame, 1, 2), trigger=lambda: tab(send)
                        )

                    with deadline("Escape did not close the carry overview"):
                        desktop.until_frame(
                            lambda frame: not selected(frame, 1, 2),
                            trigger=lambda: (send("key 1 down"), send("key 1 up")),
                        )

                tab(send)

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
    desktop.step("show real wallpaper, panel and three occupied workspace scenes")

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
        desktop.key("Super+7")
        gtk = client(stack, desktop, GTK, rb"(?i:minimize)")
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

            def sharp_cards(frame):
                x, y = card(2)
                ring = frame.pixel(x + 240, y)
                panel = contrast(frame, PANEL)
                window = contrast(frame, WINDOW_EDGE)
                foremost = miniature(frame, 1, front)
                underneath = miniature(frame, 1, back)

                return (
                    ring == FOCUS
                    and panel < panel_edge * 0.8
                    and window < gtk_edge * 0.8
                    and color_distance(foremost, RED) <= 2
                    and color_distance(underneath, GREEN) <= 2
                )

            with deadline("occupied preview cards did not appear over the blurred desktop"):
                overview = desktop.until_frame(sharp_cards, trigger=lambda: open_from(send))

            neutral_left, neutral_top = card(0)
            neutral = overview.pixel(neutral_left + 240, neutral_top)

            for index in range(3):
                left, top = card(index)
                expected = FOCUS if index == 2 else neutral
                assert color_distance(overview.pixel(left + 240, top), expected) <= 2

            desktop.step("wrap from workspace 7 to 1, then cancel to workspace 2")

            with deadline("Tab did not select the next workspace"):
                desktop.until_frame(lambda frame: selected(frame, 0), trigger=lambda: tab(send))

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
            focus_point = (focus_x + 240, focus_y)

            with deadline("Shift+Tab showed no intermediate opening frame"):
                desktop.until_frame(
                    lambda frame: (
                        frame.pixel(*focus_point) != sharp.pixel(*focus_point)
                        and not selected(frame, 2)
                        and contrast(frame, PANEL) < panel_edge * 0.98
                    ),
                    trigger=lambda: open_from(send),
                )

            def sharp_gtk(frame):
                return (
                    contrast(frame, PANEL) > panel_edge * 0.95
                    and contrast(frame, WINDOW_EDGE) > gtk_edge * 0.90
                    and frame.pixel(*focus_point) != FOCUS
                    and focused_bounds(frame) == target
                )

            with deadline("Shift release did not restore both sharp GTK and panel pixels"):
                desktop.until_frame(sharp_gtk, trigger=lambda: send("key 42 up"))

            desktop.step("hover, press, leave and click overview cards")

            with deadline("overview did not wrap to the first occupied workspace"):
                desktop.until_frame(
                    lambda frame: selected(frame, 0),
                    trigger=lambda: open_from(send),
                )

            left, top = card(1)
            edge = (left + 240, top)
            body = (left + 30, top + 280)
            neighbor_left, neighbor_top = card(2)
            neighbor = (neighbor_left + 240, neighbor_top)

            with deadline("mouseover did not change the enabled card"):
                hovered = desktop.until_frame(
                    lambda frame: color_distance(frame.pixel(*edge), (182, 188, 200)) <= 2,
                    trigger=lambda: send(f"move {left + 240} {top + 278}"),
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
                        selected(frame, 0)
                        and color_distance(frame.pixel(*edge), frame.pixel(*neighbor)) <= 2
                    ),
                    trigger=release_outside,
                )

            def click():
                send(f"move {left + 240} {top + 278}")
                send("button left down")
                send("button left up")

            with deadline("card click did not switch to the two stacked terminals"):
                desktop.until_frame(
                    lambda frame: frame.pixel(*front) == RED and frame.pixel(*back) == GREEN,
                    trigger=click,
                )

            send("key 42 up")

        changing_workspaces(desktop, stack, gtk, target, neutral)
