"""Locate the focused window outline in a captured frame and check its sides."""

import re

OUTLINE = bytes.fromhex("fd13b7")
DIVIDER = bytes.fromhex("363e44")


def outline_bounds(frame, color):
    stride = frame.stride
    left, top, right, bottom = frame.width, frame.height, 0, 0

    for y in range(frame.height):
        row = frame.data[y * stride : (y + 1) * stride]
        start = row.find(color)

        if start >= 0 and start % 3 == 0:
            left = min(left, start // 3)
            right = max(right, row.rfind(color) // 3)
            top = min(top, y)
            bottom = y

    if left < right and top < bottom:
        return left, top, right, bottom

    return None


def window_outline(frame, color, minimum=200):
    """Bounds of the window whose top stroke is the first long run of `color`.

    Unlike `outline_bounds`, stray pixels of the same color elsewhere (an
    accent also used by the panel) do not widen the result.
    """
    run = re.compile(b"(?:" + re.escape(bytes(color)) + b"){%d,}" % minimum)

    for y in range(frame.height):
        row = frame.data[y * frame.stride : (y + 1) * frame.stride]

        for found in run.finditer(row):
            if found.start() % 3:
                continue

            left, right = found.start() // 3, found.end() // 3 - 1
            x = (left + right) // 2
            want = tuple(color)
            bottom = max(below for below in range(y, frame.height) if frame.pixel(x, below) == want)

            return left, y, right, bottom

    return None


def missing_sides(frame, bounds, color, stroke=2, inset=16):
    """Names of the sides of `bounds` whose stroke is not fully `color`.

    Each side is checked pixel by pixel across its span, `inset` pixels short
    of the corners so rounded corners do not matter.
    """
    left, top, right, bottom = bounds
    want = tuple(color)
    across = range(left + inset, right - inset)
    down = range(top + inset, bottom - inset)
    spans = {
        "top": (across, range(top, top + stroke)),
        "bottom": (across, range(bottom - stroke + 1, bottom + 1)),
        "left": (range(left, left + stroke), down),
        "right": (range(right - stroke + 1, right + 1), down),
    }

    return [
        side
        for side, (xs, ys) in spans.items()
        if any(frame.pixel(x, y) != want for x in xs for y in ys)
    ]


def has_outline(frame, bounds, color, stroke=2):
    return bounds is not None and not missing_sides(frame, bounds, color, stroke)


def assert_outline(frame, bounds, color, stroke=2):
    missing = missing_sides(frame, bounds, color, stroke)
    assert not missing, f"outline {bytes(color).hex()} lacks {missing} at {bounds}"


def focused_content_center(frame, accent):
    bounds = outline_bounds(frame, accent)

    if bounds is None:
        return None

    left, top, right, bottom = bounds

    return frame.pixel((left + right) // 2, (top + bottom) // 2)


def focused_bounds(frame, active=OUTLINE):
    return outline_bounds(frame, active)
