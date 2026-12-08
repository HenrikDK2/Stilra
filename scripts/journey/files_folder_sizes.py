"""Verify recursive folder sizes through Files navigation and Details sorting."""

from files_details import column_spans, ink
from files_drag_trash import click, open_path
from files_views import RULE, row_pitch
from visuals import deadline


def fixture(parent, size):
    child = parent / "A-nested" / "inside"
    child.mkdir(parents=True)
    (child / "data.bin").write_bytes(bytes(size))
    (child / "loop").symlink_to("..")
    (parent / "B-empty").mkdir()
    (parent / "C-data").write_bytes(bytes(size + 2))
    (parent / "D-zero").touch()


def list_edges(frame):
    if row_pitch(frame) != 48:
        return None

    rule = next((y for y in range(125, 160) if frame.pixel(600, y) == RULE), None)

    if rule is None:
        return None

    left = next(x for x in range(200, 600) if frame.pixel(x, rule) == RULE)
    right = next(x for x in range(610, frame.width) if frame.pixel(x, rule) != RULE)

    return left, rule - 37, right


def size_area(frame):
    if (edges := list_edges(frame)) is None:
        return None

    left, top, right = edges
    columns = [column_spans(frame, left + 144, right, top + row * 48) for row in range(4)]

    if any(len(row) != 3 for row in columns):
        return None

    start = min(row[0][0] for row in columns) - 3
    end = max(row[0][1] for row in columns) + 4

    return left, top, start, end


def glyphs(frame, x, y, width):
    pixels = ink(frame, x, y, width, 25)
    top = min((row for _, row in pixels), default=0)

    return {(column, row - top) for column, row in pixels}


def same_glyphs(first, second):
    return bool(first and second) and len(first ^ second) <= len(first | second) / 5


def sizes(frame, area):
    _, top, start, end = area
    return [glyphs(frame, start, top + row * 48, end - start) for row in range(4)]


def matching_sizes(frame):
    if (area := size_area(frame)) is None:
        return False

    nested, empty, reference, zero = sizes(frame, area)

    return (
        same_glyphs(nested, reference)
        and same_glyphs(empty, zero)
        and not same_glyphs(nested, empty)
    )


def shows_first(frame, name):
    """Whether the first row shows the folder `name`; false when the list is not drawn."""
    edges = list_edges(frame)

    if edges is None:
        return False

    left, top, _ = edges

    return same_glyphs(glyphs(frame, left + 44, top, 100), name)


def inspect_size_order_stability(desktop, listed, name, end, second):
    """Visit size-sorted folders and check every frame for rows moving after the listing."""
    third = second.parent / "third"
    fixture(third, 70000)

    # Thousands of nested folders make measurement outlast the listing, so
    # an unsized first frame would show the nested folder before its size.
    for index in range(6000):
        (third / "A-nested" / "inside" / f"d{index}").mkdir()

    click(desktop, end - 14, 77)

    with deadline("Size sort did not put the empty folder first"):
        shot = desktop.until_frame(
            lambda shot: not shows_first(shot, name) and matching_sizes(shot)
        )

    large = sizes(shot, size_area(shot))[1]
    _, top, start, end = size_area(shot)
    listing = []

    desktop.step("size-sorted first visit lists before measuring and fills sizes in place")

    def unmeasured_first(shot):
        """Wait for the listing with the nested size blank, then for sizes filled in place."""
        if list_edges(shot) is None:
            return False

        if not listing:
            # The previous view shows every size; the new listing must not wait for any.
            listing.extend([True] * (not glyphs(shot, start, top, end - start)))
            assert not listing or shows_first(shot, name), "Unmeasured folder was not first"
            return False

        assert shows_first(shot, name), "Rows moved when a folder size arrived"
        nested, empty, zero, reference = sizes(shot, (None, top, start, end))

        return (
            same_glyphs(nested, reference)
            and same_glyphs(empty, zero)
            and not same_glyphs(nested, empty)
        )

    with deadline("Size-sorted first visit did not list before measuring the nested folder"):
        shot = desktop.until_frame(
            unmeasured_first, trigger=lambda: open_path(desktop, third, listed)
        )

    large = sizes(shot, (None, top, start, end))[0]

    for step, target in (("revisit", second), ("second revisit", third)):
        desktop.step(f"size-sorted {step} shows final order on its first frame")

        def final(shot, previous=large):
            if list_edges(shot) is None:
                return False

            # The first visit's in-place order still shows until the revisit lists.
            if same_glyphs(sizes(shot, (None, top, start, end))[0], previous):
                return False

            assert not shows_first(shot, name), "Rows reordered after the listing appeared"
            area = size_area(shot)

            return (
                area is not None
                and matching_sizes(shot)
                and not same_glyphs(sizes(shot, area)[1], previous)
            )

        with deadline(f"Size-sorted {step} did not show the final order"):
            shot = desktop.until_frame(
                final, trigger=lambda target=target: open_path(desktop, target, listed)
            )

        large = sizes(shot, size_area(shot))[1]

    click(desktop, list_edges(shot)[0] + 65, 77)

    with deadline("Name sort did not restore the folder order"):
        desktop.until_frame(lambda shot: shows_first(shot, name))


def inspect_folder_sizes(desktop, listed, config, theme, trace):
    config.write_text(theme)
    trace(b"files-config-reloaded")
    directory = desktop.home / ".folder-sizes"
    first = directory / "first"
    second = directory / "second"
    fixture(first, 997)
    fixture(second, 8200)

    desktop.step("see nested logical bytes and an empty folder in Details")
    open_path(desktop, first, listed)
    desktop.key("Ctrl+1")

    with deadline("Details did not match recursive and empty folder sizes to file sizes"):
        frame = desktop.until_frame(matching_sizes)

    desktop.step("sort measured folder sizes while keeping folders grouped")
    area = size_area(frame)
    left, top, _, end = area
    large, zero, _, _ = sizes(frame, area)
    name = glyphs(frame, left + 44, top, 100)

    for row, expected in ((1, [zero, large, zero, large]), (0, [large, zero, large, zero])):
        with deadline("Details did not sort folders by measured size"):
            desktop.until_frame(
                lambda shot, row=row, expected=expected: (
                    all(
                        same_glyphs(actual, target)
                        for actual, target in zip(sizes(shot, area), expected)
                    )
                    and same_glyphs(glyphs(shot, left + 44, top + row * 48, 100), name)
                ),
                trigger=lambda: click(desktop, end - 14, 77),
            )

    desktop.step("reload with Ctrl+R keeps sizes and sort order in place")
    desktop.key("Ctrl+R")
    listed(first)

    with deadline("Reload dropped measured folder sizes or changed their order"):
        desktop.until_frame(
            lambda shot: all(
                same_glyphs(actual, target)
                for actual, target in zip(sizes(shot, area), [large, zero, large, zero])
            )
        )

    desktop.step("round trip Details to Grid and back keeps size order")
    desktop.key("Ctrl+2")
    desktop.key("Ctrl+1")

    with deadline("Details view switch changed the sorted size rows"):
        desktop.until_frame(
            lambda shot: (
                size_area(shot) == area
                and all(
                    same_glyphs(actual, target)
                    for actual, target in zip(sizes(shot, area), [large, zero, large, zero])
                )
                and same_glyphs(glyphs(shot, left + 44, top, 100), name)
            )
        )

    click(desktop, left + 65, 77)
    desktop.step("navigate to a folder with the same names but different nested bytes")
    open_path(desktop, second, listed)

    with deadline("Details did not measure folders in the new listing"):
        desktop.until_frame(
            lambda shot: matching_sizes(shot) and not same_glyphs(sizes(shot, area)[0], large)
        )

    inspect_size_order_stability(desktop, listed, name, end, second)

    desktop.step("animated size fade ends on the final text")
    config.write_text(theme.replace("animations = off", "animations = on"))
    trace(b"files-config-reloaded")
    open_path(desktop, first, listed)

    with deadline("Animated folder sizes did not settle on their final text"):
        desktop.until_frame(matching_sizes)

    config.write_text(theme)
    trace(b"files-config-reloaded")

    desktop.key("Alt+Home")
    listed(desktop.home)
