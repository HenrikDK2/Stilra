"""Locate the focus mark or focused floating stroke in a captured frame."""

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


def floating_focus(active=OUTLINE, divider=DIVIDER):
    return bytes((a + 2 * b) // 3 for a, b in zip(active, divider, strict=True))


def focused_content_center(frame, accent):
    bounds = outline_bounds(frame, floating_focus(accent)) or outline_bounds(frame, accent)

    if bounds is None:
        return None

    left, top, right, bottom = bounds
    y = frame.height // 2 if bottom - top < 8 else (top + bottom) // 2

    return frame.pixel((left + right) // 2, y)


def focused_bounds(frame, active=OUTLINE, divider=DIVIDER):
    mark = outline_bounds(frame, active)

    if mark is None:
        return outline_bounds(frame, floating_focus(active, divider))

    mark_left, top, mark_right, mark_bottom = mark
    stroke = mark_bottom - top + 1

    if stroke > 8:
        return mark

    mid = (mark_left + mark_right) // 2
    quiet = tuple(divider)

    if top + stroke >= frame.height:
        return None

    row = frame.row(top + stroke)
    left = next(
        (x - stroke + 1 for x in range(mid, -1, -1) if row[x * 3 : x * 3 + 3] == divider),
        None,
    )
    right = next(
        (x + stroke - 1 for x in range(mid, frame.width) if row[x * 3 : x * 3 + 3] == divider),
        None,
    )

    if left is None or right is None or left < 0 or right >= frame.width:
        return None

    for y in range(top + stroke, frame.height):
        if frame.pixel(left + stroke, y) == quiet and frame.pixel(right - stroke, y) == quiet:
            return left, top, right, min(y + stroke - 1, frame.height - 1)

    return None
