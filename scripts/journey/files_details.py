"""Verify Files Details column text and sorting through real input and frames."""

import os
import re
from datetime import datetime, timezone

from files_drag_trash import click
from files_double_click import double_click_interval
from files_drive_layout import assert_resting_dividers, stroke_groups
from files_views import RULE, row_pitch
from visuals import deadline


# Divider stroke colours at rest and hovered, which are not heading text.
STROKES = [RULE]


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
        and frame.pixel(x + column, y + row) not in STROKES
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


def sidebar_edge(frame, rule_y):
    """The sidebar's 1-pixel outline, which the heading rule meets."""
    edge = next(x for x in range(200, 600) if frame.pixel(x, rule_y) == RULE)
    assert frame.pixel(edge + 1, rule_y) == RULE, "heading rule must meet the sidebar outline"

    return edge


def assert_sidebar_outline(frame, edge, rule_y):
    """The outline runs unbroken from the heading row down to the footer rule."""
    footer = next(
        y for y in range(frame.height - 40, rule_y, -1) if frame.pixel(edge + 40, y) == RULE
    )
    gaps = [y for y in range(rule_y - 36, footer) if frame.pixel(edge, y) != RULE]

    assert not gaps, f"sidebar outline broken at rows {gaps[:5]}"
    assert frame.pixel(edge - 1, rule_y + 60) != RULE, "sidebar outline thicker than one pixel"


def assert_headings_left(frame, divider, spans):
    """Each heading starts at its column's text inset, like its cells."""
    heading = column_spans(frame, divider, frame.width, 64)[-3:]
    assert len(heading) == 3, heading
    size, date, kind = spans
    # Size starts one column gap past the Name divider, like its cells.
    assert 20 <= heading[0][0] - divider <= 36, (heading, divider)
    assert abs(heading[0][0] - size[0]) <= 2, (heading, spans)
    assert abs(heading[1][0] - date[0]) <= 2, (heading, spans)
    assert abs(heading[2][0] - kind[0]) <= 2, (heading, spans)

    return heading[0]


def inspect_details_columns(desktop):
    desktop.step("see complete Modified dates and left-aligned sizes in Details")
    frame = desktop.until_frame(
        lambda frame: row_pitch(frame) == 48 and frame.pixel(600, 242) != RULE
    )
    rule_y = next(y for y in range(125, 160) if frame.pixel(600, y) == RULE)
    left = sidebar_edge(frame, rule_y) + 1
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
    assert size[0] == lower[0][0], (upper, lower)

    desktop.step("see the sidebar outline and left-aligned headings")
    assert_sidebar_outline(details, left - 1, rule_y)
    dividers = stroke_groups(details, RULE, left, 77)
    heading = assert_headings_left(details, dividers[0][0], upper)
    assert heading[1] - heading[0] <= 32, heading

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

    desktop.step("click Size and see its sort marker at the column end")
    size_marker = (dividers[1][0] - 22, 65, 24, 28)

    for descending in (False, True):
        with deadline(f"Size sort chevron did not settle, descending={descending}"):
            desktop.until_frame(
                lambda frame: chevron(frame, size_marker, descending),
                trigger=lambda: click(desktop, size[0] + 8, 77),
            )


def resize_details(desktop, env, config, file_window):
    folder = desktop.home / ".details-widths"
    folder.mkdir()

    for name in ("A.txt", "B.txt", "C.txt"):
        (folder / name).write_bytes(bytes(1100))

    with file_window(desktop, folder, env, config) as (process, trace, _):
        desktop.step("drag each Details divider and see live alignment")
        frame = desktop.until_frame(lambda frame: row_pitch(frame) == 48)
        rule_y = next(y for y in range(125, 160) if frame.pixel(600, y) == RULE)
        left = sidebar_edge(frame, rule_y) + 1
        right = next(x for x in range(610, frame.width) if frame.pixel(x, rule_y) != RULE)
        top = rule_y - 37

        def metadata(frame):
            return column_spans(frame, left + 112, right, top)

        def type_end(frame):
            columns = metadata(frame)

            if len(columns) == 3:
                spans = column_spans(frame, columns[-1][0] - 3, right, 64)

                if spans:
                    return spans[-1][1]

            return 0

        frame = desktop.until_frame(lambda frame: len(metadata(frame)) == 3)
        desktop.step("see thin resting dividers on every heading and stronger hover feedback")
        heading_y = 77
        dividers = assert_resting_dividers(frame, RULE, left, heading_y, 4)
        divider_x = dividers[0][0]
        hovered = desktop.until_frame(
            lambda frame: (
                frame.pixel(divider_x, heading_y) not in (RULE, frame.pixel(left, heading_y))
            ),
            trigger=lambda: desktop.pointer(f"move {divider_x} {heading_y}"),
        )
        STROKES.append(hovered.pixel(divider_x, heading_y))
        desktop.until_frame(
            lambda frame: frame.pixel(divider_x, heading_y) == RULE,
            trigger=lambda: desktop.pointer("move 1000 500"),
        )
        first_type_end = type_end(frame)
        frame = desktop.until_frame(
            lambda frame: type_end(frame) > first_type_end + 6,
            trigger=lambda: click(desktop, metadata(frame)[-1][0] + 8, 77),
        )

        def signature(frame):
            columns = metadata(frame)

            if len(columns) == 3:
                return (columns[0][0], columns[1][0], columns[2][0], type_end(frame))

            return ()

        def move_and_check_cursor(x, y, shape):
            desktop.pointer(f"move {x} {y}")
            trace(b"files-details-cursor " + shape)

        for index in range(4):
            # A frame without hover feedback shows every resting divider.
            frame = desktop.until_frame(
                lambda frame: len(stroke_groups(frame, RULE, left, heading_y)) == 4
            )
            widths = signature(frame)
            strokes = stroke_groups(frame, RULE, left, heading_y)
            x = strokes[index][0]
            delta = -18 if index == 0 else 18
            # Size cells sit at their column's left edge, so only the Name divider moves them.
            first_moved = (0, 1, 2, 3)[index]
            expected = tuple(
                value + (delta if field >= first_moved else 0) for field, value in enumerate(widths)
            )
            samples = set()

            def aligned(frame):
                actual = signature(frame)
                samples.add(actual)

                return len(actual) == 4 and all(abs(a - e) <= 2 for a, e in zip(actual, expected))

            try:
                with deadline(f"Details divider {index + 1} did not resize live"):
                    frame = desktop.until_frame(
                        aligned,
                        trigger=lambda: desktop.pointer(
                            f"move {x} 77", "button left down", f"move {x + delta} 44"
                        ),
                    )
                    trace(b"files-details-cursor EwResize")
                    desktop.pointer("button left up")
                    trace(b"files-details-cursor Default")
                    move_and_check_cursor(left + 30, 77, b"Pointer")
            except AssertionError as error:
                error.add_note(
                    f"strokes={strokes}, x={x}, original={widths}, "
                    f"expected={expected}, frames={samples}"
                )
                raise

        expected = signature(frame)
        desktop.pointer(
            f"move {expected[2] + 8} 77", "button left down", "move 550 44", "button left up"
        )
        # Grid labels (A/B/C.txt) also form three ink spans in the Details metadata band, so
        # `not signature` never held; the grid view has no heading dividers at all.
        desktop.until_frame(
            lambda frame: not stroke_groups(frame, RULE, left, heading_y),
            trigger=lambda: desktop.key("Ctrl+2"),
        )
        desktop.until_frame(
            lambda frame: signature(frame) == expected, trigger=lambda: desktop.key("Ctrl+1")
        )
        desktop.key("Ctrl+w")
        assert process.wait(timeout=5) == 0

    desktop.step("reopen Details with four resized columns and Type sort intact")
    assert "sort = type\n" in config.read_text()

    with file_window(desktop, folder, env, config):
        desktop.until_frame(lambda frame: signature(frame) == expected)


def resize_sidebar(desktop, env, config, file_window):
    folder = desktop.home / ".sidebar-width"
    folder.mkdir()
    (folder / "A.txt").write_bytes(bytes(1100))

    def name_left(frame):
        spans = column_spans(frame, 244, 700, 64)

        return spans[0][0] if spans else 0

    with file_window(desktop, folder, env, config) as (process, trace, _):
        desktop.step("drag the sidebar edge and see the file list follow it live")
        frame = desktop.until_frame(lambda frame: name_left(frame) > 0)
        original = name_left(frame)
        rule_y = next(y for y in range(125, 160) if frame.pixel(600, y) == RULE)
        edge = next(x for x in range(200, 600) if frame.pixel(x, rule_y) == RULE)
        desktop.pointer(f"move {edge} 300")

        try:
            trace(b"files-details-cursor EwResize")
        except TimeoutError as error:
            error.add_note(f"edge={edge} rule_y={rule_y}")
            raise

        with deadline("sidebar did not resize live"):
            desktop.until_frame(
                lambda frame: abs(name_left(frame) - original - 60) <= 2,
                trigger=lambda: desktop.pointer("button left down", f"move {edge + 60} 300"),
            )

        desktop.pointer("button left up")
        desktop.pointer("move 1000 300")
        trace(b"files-details-cursor Default")
        desktop.key("Ctrl+w")
        assert process.wait(timeout=5) == 0

    desktop.step("reopen Files with the saved sidebar width")
    assert re.search(r"^\s*sidebar-width = \d+$", config.read_text(), re.MULTILINE)

    with file_window(desktop, folder, env, config):
        desktop.until_frame(lambda frame: abs(name_left(frame) - original - 60) <= 2)

    double_click_interval(desktop, env, config, file_window)
