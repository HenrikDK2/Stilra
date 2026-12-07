"""Verify the compositor's themed pointer in a capture containing the cursor."""

import struct
from pathlib import Path

from frame_pixels import Frame
from visuals import deadline


def cursor_pixels(path, nominal):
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

    return [
        (index % width - hot_x, index // width - hot_y, (p >> 16) & 255, (p >> 8) & 255, p & 255)
        for index, p in enumerate(pixels)
        if p >> 24 == 255
    ]


def assert_cursor(desktop, x, y, *names):
    root = Path(desktop.env["XCURSOR_PATH"]) / "Sunity-cursors/cursors"
    path = next(root / name for name in names if (root / name).is_file())

    with deadline(f"capture cursor {path.name}"):
        frame = Frame.parse(desktop.run("grim", "-c", "-t", "ppm", "-"))

    assert frame.sample_size == 1

    # These editor and windows journeys both run at 1.15×.
    nominal = round(int(desktop.env.get("XCURSOR_SIZE", "24")) * 1.15)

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
    alternatives = ("default", "pointer", "grabbing", "nwse-resize", "nesw-resize")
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


def check_power_menu_feedback(desktop):
    desktop.step("hold Log out, leave its row, then release over card padding")
    title = (820, 473, 280, 36)
    before = desktop.until_frame(lambda _: True).crop(*title)
    desktop.pointer("move 960 488")
    desktop.region(title, lambda row: row.max_difference(before) > 4)
    desktop.pointer("button left down", "move 960 510", "button left up")
    desktop.golden(title, before, tolerance=2)

    desktop.step("open the confirmation with a pointer click and use its Cancel button")
    desktop.pointer("move 960 488", "button left down", "button left up")
    confirmed = desktop.region(title, lambda row: row.max_difference(before) > 45)
    desktop.pointer("move 876 590", "button left down", "button left up")
    desktop.region(title, lambda row: row.max_difference(confirmed) > 45)
