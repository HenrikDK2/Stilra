"""Verify window actions through real Wayland clients and visible geometry."""

import re
import shutil
import time
from contextlib import ExitStack, closing
from pathlib import Path

from callback_probe import pacing_journey, verify as verify_callbacks, verify_callback_loop
from drag_cadence import drag_cadence, held_drag, pause_recording, pointer_drag
from frame_pixels import Frame
from pointer_feedback import assert_cursor
from profile_wrap import verify as verify_profile_wrap
from scaled_shm import scaled_shm
from input_devices import Pad
from session_io import recorded_frames
from visuals import (
    BLUE,
    TEST_TIME_SCALE,
    TIMEOUT_SCALE,
    config_edit,
    deadline,
    desktop_color,
    first_map,
    focus_outline,
    focused_bounds,
    outline,
    visible_cursor,
    wm_event,
)
from window_focus import accent_outline, danish_text, focus_pixels, keyboard_focus, minimize_windows
from window_indicator import focus_indicator
from window_overview import carry_workspace_move, empty_workspace_overview, workspace_overview
from window_overview_escape import carry_escape_origin
from window_retile import retile_backdrop, retile_outline
from window_reservations import tile_reservations, x11_activation
from window_tiling import (
    FOOT,
    FOOT_MAP,
    client,
    normal_default,
    tile_gaps,
    tile_zones,
    wide_default,
    workspace_switch_geometry,
)


def workspace_cycle(desktop):
    desktop.step("swipe left with three fingers to switch from foot to workspace four")

    with closing(Pad(desktop.home / "touchpad")) as pad:
        start = time.monotonic_ns() // 1000
        fingers = [(0, 400, 250), (1, 550, 300), (2, 700, 250)]
        pad.down(start, *fingers)

        for index in range(1, 5):
            pad.move(start + index * 10000, *((slot, x - 65 * index, y) for slot, x, y in fingers))

        pad.up(start + 45000, 0, 1, 2)

    with deadline("configured swipe left foot visible"):
        desktop_color(desktop, BLUE)

    outline(desktop, "foot did not reappear after swipe", trigger=lambda: desktop.key("Super+1"))
    desktop.step("send the focused foot window through every workspace")

    for digit in "2345678901":
        with deadline(f"send to workspace {digit} left foot visible"):
            desktop_color(desktop, BLUE, trigger=lambda: desktop.key("Super+Shift+" + digit))

        outline(
            desktop,
            f"workspace {digit} did not show the sent window",
            trigger=lambda: desktop.key("Super+" + digit),
        )


def move_and_resize(desktop, tiled):
    desktop.step("float, move, resize, tile and fullscreen foot")
    floating = outline(
        desktop,
        "float did not shrink foot",
        lambda box: box[2] - box[0] < 1300,
        trigger=lambda: desktop.key("Super+t"),
    )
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
    timings = pointer_drag(desktop, "left", center, positions, crossed, cursor=("grabbing",))
    left, top, right, bottom = moved
    width = right - left
    corner = (right - 20, bottom - 20)
    pointer_drag(
        desktop,
        "right",
        corner,
        [(corner[0] + 90, corner[1] + 45)],
        lambda box: box[2] - box[0] >= width + 50,
        cursor=("nwse-resize", "bd_double_arrow"),
    )
    desktop.pointer("move 120 200")
    assert_cursor(desktop, 120, 200, "default")
    elapsed = ", ".join(f"{elapsed:.2f} ms" for elapsed in timings)
    print(f"drag input-to-frame {elapsed}", flush=True)
    outline(
        desktop,
        f"floating foot did not retile to {tiled}",
        lambda box: box == tiled,
        trigger=lambda: desktop.key("Super+t"),
    )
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


def drag_with_windows(desktop):
    desktop.step("drag floating foot over Files and Alacritty at 120 Hz")
    desktop.key("Super+t")
    left, top, right, bottom = outline(
        desktop, "foot did not float before the cadence drag", lambda box: box[2] - box[0] < 1300
    )
    center = ((left + right) // 2, (top + bottom) // 2)

    with ExitStack() as stack:
        with ExitStack() as grab:
            with pause_recording(desktop):
                client(stack, desktop, ["files", desktop.home], rb'app_id=Some\("files"\)')
                client(
                    stack, desktop, ["alacritty", "-e", "cat"], rb'app_id=Some\("(?i:alacritty)"\)'
                )
                desktop.run("grim", "-t", "ppm", "-g", "0,0 1x1", "-")
                send = grab.enter_context(held_drag(desktop, "left", center))
                desktop.drag_interval, desktop.drag_schedstat = drag_cadence(desktop, send, center)

            send(f"move {center[0] + 260} {center[1]}")

        outline(desktop, "cadence drag did not move foot", lambda box: box[0] > left + 40)

    desktop.key("Super+t")


def windows(desktop):
    if desktop.env.get("STILRA_SESSION_BACKEND") == "headless":
        if desktop.env["WM_BENCH_SIZE"] == "1920x1080":
            verify_profile_wrap(desktop)

    desktop.step("destroy plain surfaces and subsurfaces with pending frame callbacks")
    verify_callbacks("wm-bench", desktop.env, 4 * TIMEOUT_SCALE)

    desktop.step("keep a bufferless subsurface frame-callback loop cycling")
    verify_callback_loop(desktop.env, 4 * TIMEOUT_SCALE)
    scaled_shm(desktop)

    def settings(config):
        config = focus_outline(config)

        if re.search(r"(?m)^screenshare\s*\{", config):
            config = re.sub(r"(?m)^(\s*direct\s*=).*$", r"\1 allow", config)
        else:
            config += "\nscreenshare {\n direct = allow\n}\n"

        return (
            config
            + """
keyboard-layouts = us,de
animations {
 enabled = no
}
gestures {
 swipe-3-left = workspace 4
}
"""
        )

    desktop.step("open foot in an isolated workspace")

    try:
        if desktop.env["WM_BENCH_SIZE"] == "1920x1080":
            accent_outline(desktop)

        if desktop.env["WM_BENCH_SIZE"] != "5120x1440":
            if desktop.env.get("XKB_DEFAULT_LAYOUT") == "dk":
                desktop.step("type Danish letters and close foot during its opening animation")

                with config_edit(
                    desktop, lambda config: config + "\nanimations {\n open = linear 1500ms\n}\n"
                ):
                    danish_text(desktop)

            desktop.step("type Danish letters with an explicit keyboard layout")

            with config_edit(desktop, lambda config: config + "\nkeyboard-layouts = dk\n"):
                danish_text(desktop)

        with config_edit(desktop, settings), ExitStack() as stack:
            if desktop.env["WM_BENCH_SIZE"] == "5120x1440":
                with ExitStack() as wide_stack:
                    wide_default(desktop, wide_stack)

                if "WM_TEST_KMS_TRACE" in desktop.env:
                    visible_cursor(desktop)
                    layout = "\nlayout cadence {\n columns = 1 1\n}\n"

                    with (
                        config_edit(desktop, lambda config: config + layout),
                        ExitStack() as drag_stack,
                    ):
                        client(drag_stack, desktop, FOOT, FOOT_MAP)
                        tiled = outline(desktop, "foot has no tiled outline")
                        move_and_resize(desktop, tiled)
                        drag_with_windows(desktop)

                    desktop.step("redraw while a callback-only vblank is queued")
                    desktop.callback_pacing = pacing_journey(desktop.env)

                carry_workspace_move(desktop)
                carry_escape_origin(desktop)
                return

            focus_indicator(desktop)
            tile_reservations(desktop)
            x11_activation(desktop)
            focus_pixels(desktop)
            retile_outline(desktop)
            retile_backdrop(desktop)

            if desktop.env["WM_BENCH_SIZE"] == "1920x1080":
                empty_workspace_overview(desktop)

            foot = client(stack, desktop, FOOT, FOOT_MAP)
            tiled = outline(desktop, "foot did not tile")

            if desktop.env["WM_BENCH_SIZE"] == "1920x1080":
                normal_default(desktop, tiled)

            desktop.step("change foot opacity and check the wallpaper behind it")
            point = (850, 480)
            opaque = desktop.until_frame(lambda frame: frame.pixel(*point) != BLUE).pixel(*point)

            with config_edit(desktop, lambda config: config + "\nwindow {\n opacity = 50%\n}\n"):
                desktop.until_frame(
                    lambda frame: all(
                        abs(value - (front + back) / 2) <= 3
                        for value, front, back in zip(
                            frame.pixel(*point), opaque, BLUE, strict=True
                        )
                    )
                )

            tile_zones(desktop, tiled)
            tile_gaps(desktop, tiled)
            outline(desktop, "restoring layout did not restore foot", lambda box: box == tiled)
            workspace_cycle(desktop)
            workspace_switch_geometry(desktop, tiled)
            carry_workspace_move(desktop)
            carry_escape_origin(desktop)

            if desktop.env["WM_BENCH_SIZE"] == "1920x1080":
                workspace_overview(desktop)

            outline(desktop, "closing second foot did not restore tile", lambda box: box == tiled)
            move_and_resize(desktop, tiled)
            desktop.step("float and retile foot by changing workspace mode")
            # The panel displays modes but has no control for the set_mode request.
            fixture = (
                Path(shutil.which("wm", path=desktop.env["PATH"])).parent / "examples/flow-client"
            )
            # Only the launched panel may send panel requests unless the app rule allows it.
            control = "\napp flow-client {\n panel-control = allow\n}\n"

            with config_edit(desktop, lambda config: config + control):
                desktop.run(fixture, "panel-float")
                outline(
                    desktop,
                    "workspace float did not restore the dragged window",
                    lambda box: box[2] - box[0] < 1300,
                )
                desktop.run(fixture, "panel-tile")

            outline(desktop, "workspace tiling did not restore foot", lambda box: box == tiled)
            keyboard_focus(desktop)
            outline(desktop, "foot did not retile", lambda box: box == tiled)
            minimize_windows(desktop, tiled)
            desktop.step("switch keyboard layout and restore it")

            for name in (b"de", b"us"):
                started = time.monotonic_ns()
                desktop.key("Super+Shift+space")

                with deadline(f"keyboard layout switch did not display {name.decode()}"):
                    first_map(desktop, rb'namespace="osd[^"]*"', started)
                    command = rb"category=launch command=.*osd.*layout.*" + name
                    wm_event(desktop, command + rb".*msg=exit status: 0", started)

            desktop.step("watch foot fade out with the configured close animation")
            close_duration = 480 * TEST_TIME_SCALE

            with (
                config_edit(
                    desktop,
                    lambda config: config.replace(
                        "animations {\n enabled = no",
                        f"animations {{\n enabled = yes\n close = linear {close_duration}ms",
                    ),
                ),
                closing(recorded_frames(desktop.frames)) as frames,
            ):
                foreground = desktop.until_frame(lambda frame: frame.pixel(*point) != BLUE).pixel(
                    *point
                )
                desktop.key("Super+d")
                foot.wait(timeout=4 * TIMEOUT_SCALE)

                with deadline("closing foot showed no intermediate opacity"):
                    assert any(
                        min(foreground[2], BLUE[2]) + 3
                        < Frame.parse(data).pixel(*point)[2]
                        < max(foreground[2], BLUE[2]) - 3
                        for data in frames
                    )

            with deadline("closing foot did not reveal the desktop"):
                desktop_color(desktop, BLUE)

            visible_cursor(desktop)
    finally:
        desktop.key("Super+1")
