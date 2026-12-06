"""Verify Files Details column text and sorting through real input and frames."""

import os
from datetime import datetime, timezone

from files_drag_trash import click
from files_views import RULE, row_pitch
from visuals import deadline


def inspect_details(desktop, target, listed, open_row):
    fixtures = (
        (".hidden", 500, None),
        ("A.txt", 1100, 2024),
        ("B.txt", 8800, 2023),
    )

    for name, size, year in fixtures:
        path = target / name
        path.write_bytes(bytes(size))

        if year is not None:
            stamp = datetime(year, 11, 28, 12, tzinfo=timezone.utc).timestamp()
            os.utime(path, (stamp, stamp))

    open_row(desktop, target, listed)
    inspect_details_columns(desktop)

    for name, _, _ in fixtures:
        (target / name).unlink()

    desktop.key("Alt+Home")
    listed(desktop.home)
    desktop.pointer("move 400 77", "button left down", "button left up")


def ink(frame, x, y, width, height):
    return {
        (column, row)
        for row in range(height)
        for column in range(width)
        if min(frame.pixel(x + column, y + row)) > 85
    }


def column_spans(frame, left, right, y):
    xs = sorted({x + left for x, _ in ink(frame, left, y, right - left, 25)})
    spans = []

    for x in xs:
        if not spans or x - spans[-1][1] > 15:
            spans.append([x, x])
        else:
            spans[-1][1] = x

    return spans


def inspect_details_columns(desktop):
    desktop.step("see complete Modified dates and right-aligned sizes in Details")
    frame = desktop.until_frame(
        lambda frame: row_pitch(frame) == 48 and frame.pixel(600, 242) != RULE
    )
    rule_y = next(y for y in range(125, 160) if frame.pixel(600, y) == RULE)
    left = next(x for x in range(200, 600) if frame.pixel(x, rule_y) == RULE)
    right = next(x for x in range(610, frame.width) if frame.pixel(x, rule_y) != RULE)
    top = rule_y - 37

    def spans(frame, row):
        return column_spans(frame, left + 112, right, top + row * 48)

    def with_metadata(frame):
        return len(spans(frame, 0)) >= 2 and len(spans(frame, 1)) >= 2

    def row_ink(frame, row, start, end):
        points = ink(frame, start, top + row * 48, end - start, 25)
        first = min((y for _, y in points), default=0)

        return {(x, y - first) for x, y in points}

    details = desktop.until_frame(with_metadata)
    upper, lower = spans(details, 0), spans(details, 1)
    assert len(upper) == len(lower) == 3, (upper, lower)
    size, date, kind = upper
    assert date[0] == lower[1][0], (upper, lower)
    assert 77 <= date[1] - date[0] <= 97, date
    assert 77 <= lower[1][1] - date[0] <= 97, lower[1]
    dates = [row_ink(details, index, date[0] - 2, kind[0] - 3) for index in range(2)]
    # Both dates start with "28 Nov" and end in different four-digit years.
    assert {point for point in dates[0] if point[0] < 48} == {
        point for point in dates[1] if point[0] < 48
    }
    assert dates[0] != dates[1]
    assert min(date[0] - size[1] - 1, kind[0] - max(date[1], lower[1][1]) - 1) >= 27
    assert size[1] == lower[0][1]

    desktop.step("show and hide a file with Ctrl+H")
    sizes = [row_ink(details, index, size[0] - 8, size[1] + 3) for index in range(2)]
    assert sizes[0] != sizes[1]
    assert 39 <= size[1] - size[0] <= 45, size

    def size_ink(frame, row):
        return row_ink(frame, row, size[0] - 8, size[1] + 3)

    desktop.until_frame(
        lambda frame: size_ink(frame, 0) != sizes[0] and size_ink(frame, 1) == sizes[0],
        trigger=lambda: desktop.key("Ctrl+h"),
    )
    desktop.until_frame(
        lambda frame: [size_ink(frame, index) for index in range(2)] == sizes,
        trigger=lambda: desktop.key("Ctrl+h"),
    )

    def chevron(frame, marker, descending):
        original = details.crop(*marker)
        area = frame.crop(*marker)
        points = [
            (x, y)
            for y in range(area.height)
            for x in range(area.width)
            if area.pixel(x, y) != original.pixel(x, y)
        ]

        if not points:
            return False

        leftmost = min(x for x, _ in points)
        rightmost = max(x for x, _ in points)
        middle = (leftmost + rightmost) // 2
        wings = [y for x, y in points if x in (leftmost, rightmost)]
        tip = [y for x, y in points if x == middle]

        return (
            rightmost - leftmost >= 5
            and tip
            and (max(tip) > max(wings) if descending else min(tip) < min(wings))
        )

    desktop.step("click Modified and see ascending then descending dates and chevrons")
    marker = (max(date[0], kind[0] - 53), 65, 24, 28)

    def sorted_dates(frame, descending):
        labels = [row_ink(frame, index, date[0] - 2, kind[0] - 3) for index in range(2)]
        expected = dates if descending else dates[::-1]

        return labels == expected and chevron(frame, marker, descending)

    for descending in (False, True):
        with deadline(f"Modified sort and chevron did not settle, descending={descending}"):
            desktop.until_frame(
                lambda frame: sorted_dates(frame, descending),
                trigger=lambda: click(desktop, date[0] + 16, 77),
            )

    desktop.step("click Size and see its sort marker without moving the label")
    size_marker = (size[1] - 47, 65, 24, 28)

    for descending in (False, True):
        with deadline(f"Size sort chevron did not settle, descending={descending}"):
            desktop.until_frame(
                lambda frame: chevron(frame, size_marker, descending),
                trigger=lambda: click(desktop, size[1] - 12, 77),
            )
