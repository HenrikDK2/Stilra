"""Pixel checks and reference captures for headless greeter flows."""

import os
from pathlib import Path

from frame_pixels import Frame


def metrics(frame):
    unit = min(frame.height, 1800)
    top = (frame.height - unit * 338 // 1000) // 2
    field = top + sum(unit * part // 1000 for part in (24, 100, 12, 36, 19))

    return frame.width // 2, field


def frame_matching(frames, predicate):
    for raw in frames:
        frame = Frame.parse(raw)

        if predicate(frame):
            return frame


def text_area(frame):
    center, field = metrics(frame)

    unit = min(frame.height, 1800)

    return frame.crop(
        center - unit // 5, field + unit * 55 // 1000 - 1, unit * 2 // 5, unit // 20
    ).data


def danger(frame):
    pixels = text_area(frame)

    return any(red > 145 and red > green + 35 for red, green in zip(pixels[::3], pixels[1::3]))


def blurred(frame):
    top = frame.pixel(0, 0)
    middle = frame.pixel(0, frame.height // 2)
    bottom = frame.pixel(0, frame.height - 1)

    return top[2] > middle[2] > bottom[2] > 45 and top[2] < 155


def focused(frame, *, answer):
    center, field = metrics(frame)
    unit = min(frame.height, 1800)
    field_width = unit * 408 // 1000 - unit * 52 // 1000
    submit_height = unit * 49 // 1000 - 2 * (unit * 5 // 1000)
    submit_x = (frame.width - field_width) // 2 + field_width - unit * 5 // 1000
    point = (
        (center, field - 3)
        if answer
        else (submit_x - (submit_height + 1) // 2, field + unit * 5 // 1000)
    )
    red, green, blue = frame.pixel(*point)

    return red > 180 and green > 100 and green > blue + 25


def caps_hint(frame):
    center, field = metrics(frame)
    unit = min(frame.height, 1800)
    pixels = frame.crop(center - 30, field + unit * 55 // 1000 - 1, 60, unit * 19 // 1000).data

    return max(pixels) > 160


def submit_arrow(frame):
    _, field = metrics(frame)
    unit = min(frame.height, 1800)
    width = unit * 408 // 1000 - unit * 52 // 1000
    inset = unit * 5 // 1000
    side = unit * 49 // 1000 - 2 * inset
    right = (frame.width - width) // 2 + width - inset
    margin = side // 4
    glyph = frame.crop(
        right - side + margin,
        field + inset + margin,
        side - 2 * margin,
        side - 2 * margin,
    )

    return max(glyph.data) > 170


def reference(name, frame):
    if path := os.getenv(name):
        Path(path).write_bytes(f"P6\n{frame.width} {frame.height}\n255\n".encode() + frame.data)
