"""Frame probes for workspace overview cards at the 1920x1080 journey layout."""

FOCUS = (247, 181, 74)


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
