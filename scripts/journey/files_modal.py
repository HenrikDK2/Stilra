"""Locate the shared frosted modal (stilra_ui Modal) in Files frames.

Geometry mirrors libs/toolkit/ui/src/widgets/modal.rs: 24 px inset, 24 px
title line, 4 px title gap, 32 px trailing action row, Cancel 88 / primary
124 minimum widths with an 8 px gap. The test theme tints glass purple.
"""

from visuals import deadline

SCALE = 1.15
INSET = 24
TITLE = 24 + 4
ACTIONS = 32


def glass(pixel):
    red, green, blue = pixel
    return 45 < red < 130 and blue - red > 21 and blue - green > 34


def _run(values, start, stop, step=1):
    """Longest run of glass samples as (length, first)."""
    best, first, length = (0, 0), None, 0

    for position in range(start, stop, step):
        if values(position):
            first = position if first is None else first
            length += step
            best = max(best, (length, first))
        else:
            first, length = None, 0

    return best


def modal_card(frame, fill=glass):
    """Physical (x, y, width, height) of the card whose pixels match `fill`, or None.

    `fill` defaults to the test theme's glass tint; a window without a glass layer paints
    the card opaque, so callers pass a predicate for that fill instead.
    """
    rows = range(frame.height // 4, frame.height * 3 // 4, 6)
    width, left, _ = max(
        (*_run(lambda x, y=y: fill(frame.pixel(x, y)), 0, frame.width, 2), y) for y in rows
    )

    if width < 400:
        return None

    column = left + 20
    height, top = _run(lambda y: fill(frame.pixel(column, y)), 0, frame.height)

    return (left, top, width, height)


def logical(value):
    return round(value * SCALE)


def button_widths(labels):
    """Modal::button_width for each label; the last one is the primary."""
    last = len(labels) - 1

    return [
        max(len(label) * 7 + 32, 124 if index == last else 88) for index, label in enumerate(labels)
    ]


def buttons(card, labels):
    """Centres of the trailing action row in reading order."""
    x, y, width, height = card
    centre_y = y + height - logical(INSET + ACTIONS / 2)
    right = x + width - logical(INSET)
    centres = []

    for size in reversed(button_widths(labels)):
        centres.append((right - logical(size / 2), centre_y))
        right -= logical(size + 8)

    return centres[::-1]


def content(card, top=0, height=0):
    """A content line `top` logical px below the title, as a physical rect."""
    x, y, width, _ = card

    return (
        x + logical(INSET),
        y + logical(INSET + TITLE + top),
        width - logical(2 * INSET),
        logical(height),
    )


def centre(rect):
    x, y, width, height = rect

    return (x + width // 2, y + height // 2)


def card_frame(desktop, message):
    """The first frame showing the frosted modal, and the card's rect."""
    with deadline(message):
        frame = desktop.until_frame(lambda shot: modal_card(shot) is not None)

    return frame, modal_card(frame)


def above(card):
    """A point on the scrim just above the card."""
    x, y, width, _ = card

    return (x + width // 2, y - 30)


def centre_fill(frame):
    """A predicate for the most common colour across the frame's centre line."""
    y = frame.height // 2
    samples = [frame.pixel(x, y) for x in range(frame.width // 2 - 150, frame.width // 2 + 150, 3)]
    common = max(set(samples), key=samples.count)

    return lambda pixel: pixel == common
