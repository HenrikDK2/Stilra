"""Verify the compositor's themed pointer in a capture containing the cursor."""

import shutil
import struct
import subprocess
from collections import deque
from pathlib import Path

from apps import application
from frame_pixels import Frame
from visuals import deadline
from captures import capture


def allow_cursor_capture(config, *clients):
    for client in clients or ("grim",):
        config += f"\napp {client} {{\n share-direct = allow\n}}\n"

    return config


def cursor_image(path, nominal):
    data = path.read_bytes()
    magic, header_size, _, count = struct.unpack_from("<4s3I", data)
    assert magic == b"Xcur", path

    images = []

    for index in range(count):
        kind, size, offset = struct.unpack_from("<3I", data, header_size + 12 * index)

        if kind == 0xFFFD0002:
            images.append((abs(size - nominal), offset))

    _, offset = min(images, key=lambda image: image[0])
    header, _, _, _, width, height, hot_x, hot_y, _ = struct.unpack_from("<9I", data, offset)
    pixels = struct.unpack_from(f"<{width * height}I", data, offset + header)

    return width, (hot_x, hot_y), pixels


def cursor_pixels(path, nominal):
    width, (hot_x, hot_y), pixels = cursor_image(path, nominal)

    return [
        (index % width - hot_x, index // width - hot_y, (p >> 16) & 255, (p >> 8) & 255, p & 255)
        for index, p in enumerate(pixels)
        if p >> 24 == 255
    ]


def cursor_theme(desktop):
    root = Path(desktop.env["XCURSOR_PATH"]) / "Sunity-cursors/cursors"
    nominal = round(int(desktop.env.get("XCURSOR_SIZE", "24")) * 1.15)

    return root, nominal


def assert_cursor(desktop, x, y, *names):
    root, nominal = cursor_theme(desktop)
    path = next(root / name for name in names if (root / name).is_file())

    with deadline(f"capture cursor {path.name}"):
        frame = Frame.parse(desktop.run("grim", "-c", "-t", "ppm", "-"))

    assert frame.sample_size == 1

    def score(samples, left, top):
        hits = 0

        for dx, dy, red, green, blue in samples:
            px, py = left + dx, top + dy

            if 0 <= px < frame.width and 0 <= py < frame.height:
                i = 3 * (py * frame.width + px)
                hits += (
                    abs(frame.data[i] - red) <= 3
                    and abs(frame.data[i + 1] - green) <= 3
                    and abs(frame.data[i + 2] - blue) <= 3
                )

        return hits / len(samples)

    def match(candidate):
        samples = cursor_pixels(candidate, nominal)
        assert len(samples) >= 20, candidate

        return max(score(samples, x + dx, y + dy) for dx in range(-2, 3) for dy in range(-2, 3))

    # Fractional capture can blend the thin diagonal strokes into the next
    # row. Require the cursor to match its own opaque core better than other
    # shapes that could be left active by a routing or cancellation error.
    alternatives = ("default", "pointer", "text", "grabbing", "nwse-resize", "nesw-resize")
    competing = {
        name: match(root / name)
        for name in alternatives
        if name != path.name and (root / name).is_file()
    }
    best = match(path)
    assert best >= 0.40 and best > max(competing.values(), default=0) + 0.10, (
        path.name,
        x,
        y,
        best,
        competing,
        frame.width,
        frame.height,
    )


def check_save_as_feedback(desktop, x, y, children):
    action_x, action_y = x + 40, y + 16
    row = (x + 20, y + 11, 68, 12)
    desktop.step("hover Save As, press, then drag away and release")
    before_hover = desktop.until_frame(lambda _: True).crop(*row)

    with deadline("Save As hover and press feedback"):
        desktop.pointer(f"move {action_x} {action_y}")
        hover = desktop.region(row, lambda frame: frame.max_difference(before_hover) > 8)
        assert_cursor(desktop, action_x, action_y, "pointer", "hand2", "hand1")
        desktop.pointer("button left down")
        desktop.region(row, lambda frame: 3 < frame.max_difference(hover) < 70)
        assert not children(), "Save As opened on press"
        desktop.pointer("move 100 150", "button left up")
        desktop.golden(row, before_hover, tolerance=4)
        assert_cursor(desktop, 100, 150, "default", "left_ptr")


def check_button_feedback(desktop, point, outside, *, area=None):
    x, y = point
    away = "move %d %d" % outside
    enter = f"move {x} {y}"

    if area is None:
        area = (x - 9, y - 6, 18, 12)

    desktop.pointer(away)
    before = desktop.until_frame(lambda _: True).crop(*area)

    with deadline(f"button feedback at {point}"):
        desktop.pointer(enter)
        hover = desktop.region(area, lambda row: row.max_difference(before) > 3)
        assert_cursor(desktop, x, y, "pointer")
        desktop.pointer("button left down")
        desktop.region(area, lambda row: row.max_difference(hover) > 2)
        desktop.pointer(away)
        desktop.golden(area, before, tolerance=2)
        desktop.pointer(enter)
        desktop.golden(area, hover, tolerance=2)
        desktop.pointer("button left up", away)
        desktop.golden(area, before, tolerance=2)


def check_disabled_button(desktop, point, neighbor):
    x, y = point
    px, py = neighbor
    area = (px - 9, py - 6, 18, 12)
    before = desktop.until_frame(lambda _: True).crop(*area)

    with deadline(f"disabled button at {point}"):
        desktop.until_frame(
            lambda frame: frame.crop(*area).max_difference(before) > 3,
            trigger=lambda: desktop.pointer(f"move {px} {py}"),
        )
        desktop.until_frame(
            lambda frame: frame.crop(*area).max_difference(before) <= 2,
            trigger=lambda: desktop.pointer(f"move {x} {y}"),
        )
        assert_cursor(desktop, x, y, "default")


def check_drag_source_disconnect(desktop, source, x, disappeared):
    desktop.step("disconnect the drag source with the button held")
    desktop.pointer(f"move {x} 113", "button left down", "button left up")
    desktop.key("Return")
    thumbnail = bytes((235, 21, 161)) * 8
    desktop.region((x - 130, 98, 220, 60), lambda row: thumbnail in row.data)
    icon = (x, 45, 70, 50)

    with deadline("Files drag source did not map its drag icon"):
        desktop.until_frame(
            lambda frame: thumbnail in frame.crop(*icon).data,
            trigger=lambda: desktop.pointer(
                f"move {x} 113", "button left down", f"move {x + 10} 140", f"move {x} 45"
            ),
        )

    wm = Path(shutil.which("wm", path=desktop.env["PATH"]))
    argv = [wm.parent / "examples/flow-client", "cursor-session", desktop.home / "drag-cursor.raw"]
    root, nominal = cursor_theme(desktop)
    _, (hot_x, hot_y), _ = cursor_image(root / "pointer", nominal)
    assert (hot_x, hot_y) != cursor_image(root / "default", nominal)[1]

    with application(desktop, argv, stdin=subprocess.PIPE, stderr=subprocess.PIPE) as capture:
        with deadline("drag cursor session did not start"):
            next(line for line in capture.stderr if line.startswith(b"cursor ready "))

        source.terminate()
        source.wait(timeout=10)

        with deadline("disconnected Files source or its drag icon stayed visible"):
            desktop.until_frame(
                lambda frame: disappeared(frame) and thumbnail not in frame.crop(*icon).data
            )

        # The disappearance frame can be recorded before the surviving client
        # has received pointer enter and picked its own cursor.
        command = f"h {hot_x} {hot_y}\n"
        events = deque(maxlen=8)

        try:
            with deadline("surviving Files window did not restore its cursor"):
                capture.stdin.write(command.encode())
                capture.stdin.flush()

                for line in capture.stderr:
                    if line == b"cursor matched\n":
                        break

                    events.append(line.rstrip())
                else:
                    raise AssertionError("cursor session ended before reporting the pointing hand")
        except AssertionError as error:
            error.add_note(f"Cursor match command {command.strip()!r}. Events {list(events)!r}")
            raise

        assert_cursor(desktop, x, 45, "pointer")
        desktop.pointer("button left up")


def check_power_menu_feedback(desktop):
    desktop.step("check hover, press and cancelled clicks on each power row")

    for y in (428, 488, 548, 608, 668):
        check_button_feedback(desktop, (960, y), (780, 540))

    capture(desktop, "dialog-osd-power-list", (575, 270, 520, 400))
    desktop.step("open the confirmation with a pointer click and use its Cancel button")
    title = (735, 478, 300, 36)
    before = desktop.until_frame(lambda _: True).crop(*title)
    desktop.pointer("move 960 488", "button left down", "button left up")
    confirmed = desktop.region(title, lambda row: row.max_difference(before) > 45)
    capture(desktop, "dialog-osd-power-confirm", (575, 330, 520, 280))

    for x in (977, 1109):
        check_button_feedback(desktop, (x, 578), (780, 540))

    desktop.pointer("move 977 578", "button left down", "button left up")
    desktop.region(title, lambda row: row.max_difference(confirmed) > 45)
