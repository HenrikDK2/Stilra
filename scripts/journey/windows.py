"""Verify window actions through real Wayland clients and visible geometry."""

import re
import subprocess
import time
from contextlib import ExitStack
from pathlib import Path

from apps import application
from frame_pixels import Frame
from visuals import BLUE, config_edit, deadline, desktop_color, first_map, wm_event


OUTLINE = bytes((253, 19, 183))
SUNITY_FILL = (29, 36, 63)


def focused_bounds(frame):
    stride = frame.stride
    left, top, right, bottom = frame.width, frame.height, 0, 0

    for y in range(frame.height):
        row = frame.data[y * stride : (y + 1) * stride]
        start = row.find(OUTLINE)

        if start >= 0 and start % 3 == 0:
            left = min(left, start // 3)
            right = max(right, row.rfind(OUTLINE) // 3)
            top = min(top, y)
            bottom = y

    if left < right and top < bottom:
        return left, top, right, bottom

    return None


def outline(desktop, message, predicate=lambda bounds: True):
    bounds = None

    def matches(frame):
        nonlocal bounds
        bounds = focused_bounds(frame)

        return bounds is not None and predicate(bounds)

    try:
        with deadline(message):
            desktop.until_frame(matches)
    except AssertionError as error:
        raise AssertionError(f"{message}; last focused bounds: {bounds}") from error

    return bounds


def client(stack, desktop, argv, label):
    started = time.monotonic_ns()
    process = stack.enter_context(application(desktop, argv))

    with deadline(f"{argv[0]} never mapped"):
        first_map(desktop, label, started)

    return process


def workspace_cycle(desktop):
    desktop.step("send the focused foot window through every workspace")

    for digit in "2345678901":
        desktop.key("Super+Shift+" + digit)

        with deadline(f"send to workspace {digit} left foot visible"):
            desktop_color(desktop, BLUE)

        desktop.key("Super+" + digit)
        outline(desktop, f"workspace {digit} did not show the sent window")


def pointer_drag(desktop, button, start, positions, changes):
    timings = []

    with subprocess.Popen(
        ["wm-bench", "pointer"],
        env=desktop.env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    ) as pointer:
        assert pointer.stdout.readline().strip() == "ready"

        def send(command):
            pointer.stdin.write(command + "\n")
            pointer.stdin.flush()

            return int(pointer.stdout.readline())

        x, y = start
        send(f"drag {button} {x} {y}")

        try:
            for x, y in positions:
                sent = send(f"move {x} {y}")
                outline(desktop, f"{button} drag did not update window geometry", changes)
                timings.append((time.monotonic_ns() - sent) / 1e6)
        finally:
            send(f"button {button} up")
            pointer.stdin.close()
            assert pointer.wait(timeout=5) == 0

    return timings


def move_and_resize(desktop):
    desktop.step("float, move, resize, tile and fullscreen foot")
    tiled = outline(desktop, "foot has no tiled outline")
    desktop.key("Super+t")
    floating = outline(desktop, "float did not shrink foot", lambda box: box[2] - box[0] < 1300)
    left, top, right, bottom = floating
    center = ((left + right) // 2, (top + bottom) // 2)
    moved = floating

    def crossed(box):
        nonlocal moved

        if box[0] <= moved[0] + 30:
            return False

        moved = box

        return True

    positions = [(center[0] + offset, center[1]) for offset in (80, 160)]
    timings = pointer_drag(desktop, "left", center, positions, crossed)
    left, top, right, bottom = moved
    width = right - left
    corner = (right - 20, bottom - 20)
    pointer_drag(
        desktop,
        "right",
        corner,
        [(corner[0] + 90, corner[1] + 45)],
        lambda box: box[2] - box[0] >= width + 50,
    )
    elapsed = ", ".join(f"{elapsed:.2f} ms" for elapsed in timings)
    print(f"drag input-to-frame {elapsed}", flush=True)
    desktop.key("Super+t")
    outline(desktop, "floating foot did not retile", lambda box: box == tiled)
    desktop.key("Super+f")

    with deadline("fullscreen foot did not fill the output"):

        def fullscreen(frame):
            background = frame.pixel(frame.width // 2, frame.height // 2)
            points = (
                (120, 80),
                (frame.width - 80, 80),
                (120, frame.height - 80),
                (frame.width - 80, frame.height - 80),
            )

            return (
                background != BLUE
                and all(frame.pixel(x, y) == background for x, y in points)
                and not focused_bounds(frame)
            )

        desktop.until_frame(fullscreen)

    desktop.key("Super+f")
    outline(desktop, "leaving fullscreen did not restore the tile", lambda box: box == tiled)


def float_and_retile(desktop, app, tile):
    desktop.key("Super+t")
    outline(desktop, f"{app} did not float", lambda box: box != tile)
    desktop.key("Super+t")
    outline(desktop, f"{app} did not retile", lambda box: box == tile)


def keyboard_focus(desktop):
    desktop.step("tile and float GTK4 and Qt6 clients with foot")

    with ExitStack() as stack:
        gtk = client(
            stack,
            desktop,
            ["zenity", "--text-info", "--editable", "--filename=/etc/os-release"],
            rb"(?i:zenity)",
        )
        gtk_tile = outline(desktop, "GTK4 did not tile", lambda box: box[2] - box[0] < 1300)
        float_and_retile(desktop, "GTK4", gtk_tile)
        qt = client(stack, desktop, ["kdialog", "--inputbox", "Journey Qt6"], b"kdialog")
        left = outline(desktop, "Qt6 has no left tile", lambda box: box[0] < 250 and box[2] < 1300)
        float_and_retile(desktop, "Qt6", left)

        desktop.step("move keyboard focus left, right, up and down between real windows")
        desktop.key("Super+Right")
        upper = outline(desktop, "right did not focus the upper stack", lambda box: box[0] > 850)
        vertical = "Down" if upper[3] < 800 else "Up"
        desktop.key("Super+" + vertical)
        lower = outline(
            desktop,
            f"{vertical} did not focus the other stack tile",
            lambda box: box[0] > 850 and abs(box[1] - upper[1]) > 200,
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
        qt.wait(timeout=4)
        assert gtk.poll() is None, "Close targeted the GTK4 window instead of Qt6"


def visible_cursor(desktop):
    desktop.step("inspect the dark Sunity pointer in a real output capture")
    activation = (desktop.home / "activation").read_text().splitlines()[0]
    assert {"XCURSOR_THEME", "XCURSOR_PATH", "XCURSOR_SIZE"} <= set(activation.split())
    assert (Path(desktop.env["XCURSOR_PATH"]) / "Sunity-cursors/cursors/left_ptr").is_file()

    def capture():
        with deadline("grim did not capture the output with its cursor"):
            frame = Frame.parse(desktop.run("grim", "-c", "-t", "ppm", "-"))

        x = round(400 * frame.width / 1920)
        y = round(400 * frame.height / 1080)

        return frame.crop(x - 4, y - 4, 36, 36)

    desktop.pointer("move 620 440")
    baseline = capture()

    try:
        desktop.pointer("move 400 400")
        visible = capture()
        assert visible.max_difference(baseline) > 40, "captured pointer did not become visible"
        assert any(
            visible.pixel(x, y) == SUNITY_FILL
            for y in range(visible.height)
            for x in range(visible.width)
        ), "captured pointer did not use the dark Sunity fill"
    finally:
        desktop.pointer("move 960 540")


def windows(desktop):
    def settings(config):
        if re.search(r"(?m)^\s*outline-active\s*=", config):
            config = re.sub(r"(?m)^(\s*outline-active\s*=).*$", r"\1 #fd13b7", config)
        elif re.search(r"(?m)^theme\s*\{", config):
            config = re.sub(r"(?m)^theme\s*\{", "theme {\n outline-active = #fd13b7", config)
        else:
            config += "\ntheme {\n outline-active = #fd13b7\n}\n"

        return config + "\nkeyboard-layouts = us,de\napp grim {\n share-direct = allow\n}\n"

    desktop.step("open foot in an isolated workspace")

    try:
        with config_edit(desktop, settings), ExitStack() as stack:
            foot = client(stack, desktop, ["foot", "-w", "640x360"], rb'app_id=Some\("foot"\)')
            outline(desktop, "foot did not tile")
            workspace_cycle(desktop)
            move_and_resize(desktop)
            keyboard_focus(desktop)
            desktop.step("switch keyboard layout and restore it")

            for name in (b"de", b"us"):
                started = time.monotonic_ns()
                desktop.key("Super+Shift+space")

                with deadline(f"keyboard layout switch did not display {name.decode()}"):
                    first_map(desktop, rb'namespace="osd[^"]*"', started)
                    command = rb'category=launch command=.*osd.*layout.*' + name
                    wm_event(desktop, command + rb".*msg=exit status: 0", started)

            desktop.step("close foot and return to the desktop")
            desktop.key("Super+d")
            foot.wait(timeout=4)

            with deadline("closing foot did not reveal the desktop"):
                desktop_color(desktop, BLUE)

            visible_cursor(desktop)
    finally:
        desktop.key("Super+1")
