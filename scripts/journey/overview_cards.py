"""Frame probes for workspace overview cards at the 1920x1080 journey layout."""

from visuals import deadline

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


def stable_backdrop(frame):
    """Blurred desktop rows above and below the card strip, right of the parked cursor."""
    rows = [*range(0, 350, 4), *range(710, 1080, 4)]
    return [frame.row(row)[300 * 3 :] for row in rows]


def sweep_cards(desktop, send, edge, neighbor):
    """Return every frame from a pointer sweep across all cards until card 1 shows hover."""
    frames = []
    hovered = (182, 188, 200)

    def sweep():
        for index in (0, 1, 2):
            x, y = card(index)
            send(f"move {x - 8} {y + 138}")
            send(f"move {x + 240} {y + 138}")

        # Motion inside one card damages only the cursor, never the hover state.
        x, y = card(1)

        for step in range(8):
            send(f"move {x + 200 + step * 10} {y + 138}")

    def done(frame):
        frames.append(frame)
        return (
            color_distance(frame.pixel(*edge), hovered) <= 2
            and color_distance(frame.pixel(*neighbor), hovered) > 2
        )

    with deadline("pointer sweep did not settle hover on the middle card"):
        desktop.until_frame(done, trigger=sweep)

    return frames
