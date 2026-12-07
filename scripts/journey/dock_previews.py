"""Use live dock previews with real GTK windows on separate workspaces."""

import subprocess
import time

from files_cases import click
from screenshot import live_chip
from visuals import config_edit, deadline, first_map, focus_outline, focused_bounds


WALLPAPER = (34, 96, 142)


def dock_previews(desktop):
    if desktop.shot:
        return preview_interactions(desktop)

    with config_edit(desktop, focus_outline):
        preview_interactions(desktop)


def preview_interactions(desktop):
    shot = desktop.shot
    first = (224, 56, 120)
    second = (67, 175, 96)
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

    def launch(color):
        env = dict(desktop.env, GDK_BACKEND="wayland", GSK_RENDERER="cairo", GTK_A11Y="none")

        if not shot:
            env["WM_JOURNEY_MINIMIZE_COLOR"] = "#%02x%02x%02x" % color

        started = time.monotonic_ns()
        process = subprocess.Popen(["journey-minimize"], env=env)
        desktop.stack.callback(process.wait, timeout=5)
        desktop.stack.callback(process.terminate)

        with deadline("GTK preview window did not map"):
            first_map(desktop, rb"(?i:minimize)", started)

        with deadline("mapped GTK preview window did not paint its focused frame"):
            desktop.until_frame(window(color))

        return process

    desktop.step("see live previews of two GTK windows on different workspaces")
    one = launch(first)
    desktop.key("Super+2")
    two = launch(second)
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
        shot.save(frame, (0, 82, 635, 300))
        return

    with deadline("dock did not paint both live preview frames"):
        preview = desktop.until_frame(
            hover, trigger=lambda: desktop.pointer(f"move {dock[0]} {dock[1]}")
        )

    assert not live_chip(preview.crop(*live)), "dock previews showed the LIVE chip"

    desktop.step("cross the rail edge and click the second preview to switch workspace and focus")
    # At 1.15, the tile ends near x=67 and the rail ends near x=83.
    # Wait for the rail hover to clear before crossing into the popup.
    tile = (19, 201, 12, 12)

    with deadline("dock tile did not lose hover in the rail margin"):
        desktop.until_frame(
            lambda frame: frame.crop(*tile).max_difference(preview.crop(*tile)) > 5,
            trigger=lambda: desktop.pointer("move 75 220"),
        )

    desktop.pointer("move 81 220", "move 90 220", "move 260 230", "move 455 250")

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
        desktop.until_frame(
            lambda frame: frame.crop(*close).max_difference(before.crop(*close)) > 60,
            trigger=lambda: desktop.pointer(f"move {frames[1][0]} {frames[1][1]}"),
        )

    click(desktop, close[0] + close[2] // 2, close[1] + close[3] // 2)
    assert two.wait(timeout=5) == 0

    desktop.step("show the remaining window as a single preview")
    desktop.pointer("move 900 410")

    def single_preview(frame):
        return color_at(frame, frames[0], first) and not color_at(frame, frames[1], second)

    with deadline("dock did not show a single remaining live preview"):
        desktop.until_frame(
            single_preview,
            trigger=lambda: desktop.pointer(f"move {dock[0]} {dock[1]}"),
        )

    desktop.step("leave the tile and popup and wait for dismissal")

    with deadline("dock preview did not dismiss after leaving both surfaces"):
        desktop.until_frame(
            lambda frame: not color_at(frame, frames[0], first),
            trigger=lambda: desktop.pointer("move 900 410"),
        )

    one.terminate()
    one.wait(timeout=5)
    desktop.key("Super+1")
