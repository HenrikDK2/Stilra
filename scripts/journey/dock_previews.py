"""Use live dock previews with real GTK windows on separate workspaces."""

import json
import re
import shutil
import signal
import subprocess
import time
from pathlib import Path

from apps import application
from chromium_rgba import profile_command
from dock_preview_grid import preview_grid
from files_cases import click
from frame_pixels import Frame
from panel_sections import check_button_feedback
from screenshot import live_chip
from visuals import config_edit, deadline, first_map, focus_outline, focused_bounds


WALLPAPER = (34, 96, 142)


def dock_previews(desktop):
    if desktop.shot:
        return preview_interactions(desktop)

    direct = "\napp flow-client {\n share-direct = allow\n}\n"

    with config_edit(desktop, lambda text: focus_outline(text) + direct):
        preview_interactions(desktop)


def preview_interactions(desktop):
    shot = desktop.shot
    first = (224, 56, 120)
    second = (67, 175, 96)
    updated = (231, 141, 54)
    gpu = not shot and desktop.env["WM_VK_RENDER_NODE"] != "0"
    trace = gpu and desktop.env["STILRA_HEADLESS_RENDERER"] == "vulkan"
    probe = tuple(map(shot.px, (950, 380))) if shot else None
    idle = desktop.until_frame(lambda _: True) if shot else None
    dock = (41, 205)  # App after Files, below two occupied workspaces and the empty slot.
    frames = ((197, 250), (455, 250))
    live = (3, 520, 70, 260)

    def color_at(frame, position, color):
        pixel = frame.pixel(*(map(shot.px, position) if shot else position))
        return max(abs(actual - wanted) for actual, wanted in zip(pixel, color)) <= 5

    def window(color):
        if shot:
            return lambda frame: frame.pixel(*probe) != idle.pixel(*probe)

        return lambda frame: focused_bounds(frame) and color_at(frame, (950, 380), color)

    def hover(frame):
        return all(color_at(frame, point, color) for point, color in zip(frames, (first, second)))

    def launch(color, *, expect_focus=True):
        # Vulkan supplies the same dma-buf preview coverage without the slow first GL swap.
        renderer = "vulkan" if gpu else "cairo"
        env = dict(desktop.env, GDK_BACKEND="wayland", GSK_RENDERER=renderer, GTK_A11Y="none")

        if not shot:
            env["WM_JOURNEY_MINIMIZE_COLOR"] = "#%02x%02x%02x" % color
            env["WM_JOURNEY_MINIMIZE_UPDATE_COLOR"] = "#%02x%02x%02x" % updated

        started = time.monotonic_ns()
        process = subprocess.Popen(["journey-minimize"], env=env)
        desktop.stack.callback(process.wait, timeout=5)
        desktop.stack.callback(process.terminate)

        with deadline("GTK preview window did not map"):
            row = first_map(desktop, rb"(?i:minimize)", started)

        if expect_focus:
            with deadline("mapped GTK preview window did not paint its focused frame"):
                desktop.until_frame(window(color))

        return process, int(re.search(rb"\bsurface=(\d+)", row)[1])

    desktop.step("see live previews of two GTK windows on different workspaces")

    if trace:
        profile_command(desktop, "start")

    one, first_surface = launch(first)

    if not shot:
        direct_preview(desktop, first, color_at)

    desktop.key("Super+2")
    two, second_surface = launch(second)
    desktop.key("Super+1")

    with deadline("first preview workspace did not activate"):
        desktop.until_frame(window(first))

    if shot:
        x, y = map(shot.px, dock)
        header = tuple(map(shot.px, (435, 115)))

        def thumbnails_ready(frame):
            return max(frame.pixel(*header)) < 100 and all(
                min(frame.pixel(*map(shot.px, point))) > 165 for point in frames
            )

        frame = desktop.until_frame(
            thumbnails_ready,
            trigger=lambda: desktop.pointer(f"move {x} {y}"),
        )
        shot.save(frame, (0, 82, 690, 300))
        return

    with deadline("dock did not paint both live preview frames"):
        preview = desktop.until_frame(
            hover, trigger=lambda: desktop.pointer(f"move {dock[0]} {dock[1]}")
        )

    assert not live_chip(preview.crop(*live)), "dock previews showed the LIVE chip"

    desktop.step("repaint the first GTK window while its thumbnail is open")

    with deadline("preview did not show the new GTK pixels"):
        preview = desktop.until_frame(
            lambda frame: color_at(frame, frames[0], updated),
            trigger=lambda: one.send_signal(signal.SIGUSR1),
        )

    if trace:
        assert_preview_readback(desktop, (first_surface, second_surface))

    first = updated

    desktop.step("cross the rail edge and click the second preview to switch workspace and focus")
    # At 1.15, the tile ends near x=67 and the rail ends near x=83.
    # Wait for the rail hover to clear before crossing into the popup.
    tile = (19, 201, 12, 12)

    with deadline("dock tile did not lose hover in the rail margin"):
        desktop.until_frame(
            lambda frame: frame.crop(*tile).max_difference(preview.crop(*tile)) > 5,
            trigger=lambda: desktop.pointer("move 75 220"),
        )

    desktop.pointer("move 81 220", "move 90 220", "move 260 230")
    check_button_feedback(desktop, (455, 250), (260, 230), (435, 125, 25, 22))
    desktop.pointer("move 455 250")

    with deadline("second preview did not switch workspace and focus GTK"):
        desktop.until_frame(
            window(second),
            trigger=lambda: desktop.pointer("button left down", "button left up"),
        )

    desktop.step("restore a minimized GTK window from its preview")

    with deadline("GTK did not minimize"):
        desktop.until_frame(
            lambda frame: not focused_bounds(frame) and frame.pixel(950, 380) == WALLPAPER,
            trigger=lambda: click(desktop, 950, 535),
        )

    with deadline("minimized GTK window did not keep its preview"):
        desktop.until_frame(hover, trigger=lambda: desktop.pointer(f"move {dock[0]} {dock[1]}"))

    with deadline("second preview did not restore and focus GTK"):
        desktop.until_frame(window(second), trigger=lambda: click(desktop, *frames[1]))

    desktop.step("reveal a close button on hover and close the second GTK window")

    with deadline("dock did not reopen with both previews"):
        before = desktop.until_frame(
            hover, trigger=lambda: desktop.pointer(f"move {dock[0]} {dock[1]}")
        )

    close = (577, 125, 27, 27)

    with deadline("preview close button did not appear on hover"):
        revealed = desktop.until_frame(
            lambda frame: frame.crop(*close).max_difference(before.crop(*close)) > 60,
            trigger=lambda: desktop.pointer(f"move {frames[1][0]} {frames[1][1]}"),
        )

    close_point = (close[0] + close[2] // 2, close[1] + close[3] // 2)
    check_button_feedback(
        desktop, close_point, frames[1], close, reenter=False, before=revealed.crop(*close)
    )
    assert two.poll() is None
    click(desktop, *close_point)
    assert two.wait(timeout=5) == 0

    desktop.step("show the remaining window as a single preview")
    desktop.pointer("move 900 410")

    def single_preview(frame):
        return color_at(frame, frames[0], first) and not color_at(frame, frames[1], second)

    with deadline("dock did not show a single remaining live preview"):
        single = desktop.until_frame(
            single_preview,
            trigger=lambda: desktop.pointer(f"move {dock[0]} {dock[1]}"),
        )

    desktop.step("leave the tile and popup and wait for dismissal")

    with deadline("dock preview did not dismiss after leaving both surfaces"):
        desktop.until_frame(
            lambda frame: not color_at(frame, frames[0], first),
            trigger=lambda: desktop.pointer("move 900 410"),
        )

    preview_grid(desktop, dock, first, single, launch)
    direct_preview(desktop, first, color_at, close=one)
    desktop.key("Super+1")


def assert_preview_readback(desktop, surfaces):
    folder = desktop.home / "dock-preview-profile"
    profile_command(desktop, f"dump {folder}")
    profile_command(desktop, "stop")
    events = json.loads((folder / "wm.trace.json").read_text())["traceEvents"]

    for surface in surfaces:
        paths = [event["name"] for event in events if event.get("args", {}).get("arg0") == surface]
        assert "surface-zero-copy" in paths, (surface, paths)
        assert "surface-readback" in paths[paths.index("surface-zero-copy") + 1 :], (surface, paths)


def direct_preview(desktop, color, color_at, *, close=None):
    desktop.step(
        "close the GTK window while a direct frame is waiting"
        if close
        else "capture the first real GTK window through the direct toplevel protocol"
    )
    wm = Path(shutil.which("wm", path=desktop.env["PATH"]))
    frame_path = desktop.home / "direct-preview.rgb"
    argv = [
        wm.parent / "examples/flow-client",
        "capture-window",
        frame_path,
        "org.stilra.JourneyMinimize",
    ]

    with application(desktop, argv, stdin=subprocess.PIPE, stderr=subprocess.PIPE) as capture:
        with deadline("direct capture did not deliver the first GTK pixels"):
            ready = next(line for line in capture.stderr if line.startswith(b"capture ready "))
            width, height = map(int, ready.split()[2:])
            capture.stdin.write(b"f\n")
            capture.stdin.flush()
            next(line for line in capture.stderr if line.startswith(b"captured 1 "))

        frame = Frame(width, height, frame_path.read_bytes())
        center = (frame.width // 2, frame.height // 3)
        assert color_at(frame, center, color), (frame.pixel(*center), color)

        if close:
            with deadline("direct capture did not unblock when the GTK window closed"):
                capture.stdin.write(b"f\n")
                capture.stdin.flush()
                next(line for line in capture.stderr if line.startswith(b"capture requested"))
                close.terminate()
                close.wait(timeout=5)
                outcome = next(
                    line
                    for line in capture.stderr
                    if line.startswith((b"capture failed", b"captured "))
                )
                assert outcome.startswith(b"capture failed"), outcome

        capture.stdin.write(b"x\n")
        capture.stdin.flush()
        assert capture.wait(timeout=5) == 0
