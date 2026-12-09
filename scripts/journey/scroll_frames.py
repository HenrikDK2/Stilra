"""Per-frame scroll checks for surfaces that expose no trace: measure a landmark in every frame.

The shared scroller moves content smoothly, so a wheel notch must show several distinct
intermediate positions between rest and rest, never move backwards, clamp at the ends, and cost
no further frames once settled.
"""

import time

import captures
from frame_pixels import Frame

QUIET = 0.8


def trace(desktop, measure, trigger, *, still=3, limit=15.0):
    """Landmark positions of every frame after `trigger`, until `still` frames agree."""
    positions = []
    deadline = time.monotonic() + limit

    def settled(frame):
        value = measure(frame)

        if value is not None:
            positions.append(value)

        assert time.monotonic() < deadline, ("scroll never settled", positions)

        moved = len(set(positions)) > 1

        return moved and len(positions) > still and len(set(positions[-still:])) == 1

    desktop.until_frame(settled, trigger=trigger)

    return positions


def shift(reference, frame, rect, *, search=240):
    """How far the content inside `rect` moved up between `reference` and `frame`, in pixels.

    Compares whole pixel rows, so it needs no knowledge of what the surface shows; a negative
    value means the content moved down.
    """
    x, y, width, height = rect
    before = [reference.row(row)[3 * x : 3 * (x + width)] for row in range(y, y + height)]
    after = [frame.row(row)[3 * x : 3 * (x + width)] for row in range(y, y + height)]
    best, best_score = 0, -1

    def plain(row):
        return row == row[:3] * width

    for offset in sorted(range(-search, search + 1), key=abs):
        pairs = zip(before[max(offset, 0) :], after[max(-offset, 0) :], strict=False)
        # Blank rows match at every shift; only rows with content say where it went.
        score = sum(first == second and not plain(first) for first, second in pairs)

        if score > best_score:
            best, best_score = offset, score

    return best


def newest_frame(desktop):
    return max(desktop.frames.glob("*.ppm"), default=None)


def check_glide(
    name, positions, *, travel, direction, tolerance=2, minimum=5, at_most=False, animated=True
):
    """A glide of `travel` pixels in `direction` (+1 down the screen): monotonic and animated."""
    steps = [later - earlier for earlier, later in zip(positions, positions[1:], strict=False)]
    moved = positions[-1] - positions[0]
    distinct = len(set(positions))
    print(
        f"sc2 {name}: frames={len(positions)} distinct={distinct} moved={moved}"
        f" max_step={max(map(abs, steps), default=0)}",
        flush=True,
    )
    assert all(step * direction >= 0 for step in steps), (name, "moved backwards", positions)

    if at_most:
        assert 0 < moved * direction <= travel + tolerance, (name, "wrong travel", moved, travel)
    else:
        assert abs(moved - direction * travel) <= tolerance, (name, "wrong travel", moved, travel)

    if not animated:
        # Reduced motion: the content jumps to its place at once.
        assert distinct == 2, (name, "reduced motion animated", positions)
        return

    assert distinct >= minimum, (name, "jumped instead of gliding", positions)
    assert max(map(abs, steps)) < travel, (name, "one frame covered the whole travel", positions)


def assert_idle(desktop, name, *, ignore=None):
    """No frame arrives once the glide settled: an idle surface asks for nothing.

    `ignore` is a pixel rect (x, y, width, height) of something that legitimately keeps
    animating, such as a focused field's blinking caret: later frames may differ from the
    settled one inside it, and nowhere else.
    """
    before = newest_frame(desktop)
    time.sleep(QUIET)
    after = newest_frame(desktop)

    if after == before or ignore is None:
        assert after == before, (name, "frames after the scroll settled")
        return

    def masked(path):
        frame = Frame.parse(path.read_bytes())
        x, y, width, height = ignore
        rows = []

        for row in range(frame.height):
            data = bytearray(frame.row(row))

            if y <= row < y + height:
                data[3 * x : 3 * (x + width)] = bytes(3 * width)

            rows.append(bytes(data))

        return rows

    reference = masked(before)
    later = sorted(path for path in desktop.frames.glob("*.ppm") if path > before)
    assert all(masked(path) == reference for path in later), (
        name,
        "frames after the scroll settled",
    )


def shot(desktop, name):
    """Save the newest frame as a named capture, when this run writes captures."""
    captures.capture(desktop, name)
