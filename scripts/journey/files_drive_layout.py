"""Pixel checks for drive rows and Details heading dividers in Files."""

from files_sidebar import SIDEBAR_LEFT


def stroke_groups(frame, rule, left, y):
    """Contiguous runs of `rule` coloured pixels in row y, as (first, last)."""
    groups = []

    for x in range(left, frame.width):
        if frame.pixel(x, y) != rule:
            continue

        if groups and x - groups[-1][1] == 1:
            groups[-1][1] = x
        else:
            groups.append([x, x])

    return groups


def assert_resting_dividers(frame, rule, left, y, count):
    """One thin stroke per Details divider at rest."""
    groups = stroke_groups(frame, rule, left, y)

    assert len(groups) == count, f"expected {count} divider strokes, saw {groups}"
    assert all(last - first <= 1 for first, last in groups), f"dividers too thick: {groups}"

    return groups


def differs(frame, x, y, background):
    return sum(abs(a - b) for a, b in zip(frame.pixel(x, y), background)) > 45


def span(frame, y, left, right):
    """First and last x in row y that differ from the margin beyond the label area."""
    background = frame.pixel(SIDEBAR_LEFT + 272, y)
    xs = [x for x in range(left, right) if differs(frame, x, y, background)]

    return (xs[0], xs[-1]) if xs else None


def assert_drive_alignment(frame, name_center):
    """The capacity bar and its text start at one inset below the drive name."""
    _, y = name_center
    left, right = SIDEBAR_LEFT + 30, SIDEBAR_LEFT + 270
    bars = []

    for row in range(y + 14, y + 30):
        found = span(frame, row, left, right)

        if found and found[1] - found[0] > 100:
            bars.append(found)

    assert bars, "the drive capacity bar was not painted"
    bar_left = min(first for first, _ in bars)
    text_left = min(
        found[0]
        for row in range(y + 30, y + 52)
        if (found := span(frame, row, left, right)) and found[1] - found[0] < 200
    )

    assert abs(bar_left - text_left) <= 2, f"bar starts at {bar_left}, text at {text_left}"
