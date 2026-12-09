"""Pin a folder dragged from the Files list onto Bookmarks, and reorder bookmarks.

The rows below the insertion point must part with an eased gap, close again when
the pointer leaves or Escape cancels, and the saved list must have the new order.
"""

import time

from directory_events import CREATE, MODIFY, MOVED_TO, DirectoryEvents
from files_fixture import save_preview
from frame_settle import settled
from visuals import deadline

ROW = 37  # one sidebar row in frame pixels
FOLDER = (600, 113)  # the first folder row of the Home listing
CROSS = (580, 117)
LIST = (600, 400)
EDGE = 250  # pointer column at the sidebar edge, clear of the measured text
SIDEBAR = (82, 60, 283, 465)


def lit(frame, left, right, y):
    pixels = frame.row(y)[left * 3 : right * 3]

    return any(min(rgb) > 130 for rgb in zip(pixels[0::3], pixels[1::3], pixels[2::3]))


def bottom(frame, left):
    """The lowest bright row of the sidebar: it moves by one row when a gap opens."""
    return next((y for y in range(479, 199, -1) if lit(frame, left + 20, left + 185, y)), None)


def top(frame, left):
    """The first bright row of the bookmark labels."""
    return next((y for y in range(245, 340) if lit(frame, left + 51, left + 200, y)), None)


def near(value, expected):
    return value is not None and abs(value - expected) <= 2


def ease(desktop, measure, start, end, trigger, label, *, count=3, shot=None):
    """Frames until `measure` took `count` distinct values between `start` and `end`, then `end`."""
    low, high = sorted((start, end))
    mid = (start + end) / 2
    seen = set()
    saved = []
    every = []

    def observe(frame):
        value = measure(frame)
        every.append(value)

        if value is not None and low + 2 < value < high - 2:
            seen.add(value)

            # Keep the frame nearest the halfway position for the review shot.
            if shot and (not saved or abs(value - mid) < saved[0][0]):
                saved[:] = [(abs(value - mid), frame)]

        return len(seen) >= count and near(value, end)

    try:
        with deadline(f"{label}: the sidebar did not ease {start} -> {end}", 6):
            frame = desktop.until_frame(observe, trigger=trigger)
    except AssertionError as error:
        raise AssertionError(
            f"{error}; intermediate positions {sorted(seen)}; frames {every[-40:]}"
        ) from error

    if shot:
        save_preview(desktop, saved[0][1], f"{shot}-mid", SIDEBAR)
        save_preview(desktop, frame, shot, SIDEBAR)

    return sorted(seen)


def settle(desktop, left, expected, label):
    with deadline(f"{label}: the sidebar did not reach {expected}"):
        desktop.until_frame(lambda frame: near(bottom(frame, left), expected))


def seed(desktop, bookmarks, lines, left, expected, label):
    bookmarks.write_text("".join(f"{line}\n" for line in lines))
    settle(desktop, left, expected, label)


def start_drag(desktop):
    desktop.pointer(
        f"move {FOLDER[0]} {FOLDER[1]}", "button left down", f"move {CROSS[0]} {CROSS[1]}"
    )
    # Files starts the Wayland drag on this first motion; the compositor must have
    # it before the pointer moves on, or a release is not a drop.
    time.sleep(0.3)


def over(desktop, point):
    return lambda: desktop.pointer(f"move {point[0]} {point[1]}")


def release(desktop, bookmarks, label):
    with DirectoryEvents(bookmarks.parent, CREATE | MODIFY | MOVED_TO) as events:
        desktop.pointer("button left up")

        with deadline(f"{label}: the dragged folder was not pinned"):
            assert b"bookmarks" in events.names(timeout=5)

    return bookmarks.read_text().splitlines()


def pin(desktop, bookmarks, lines, spec, left, base):
    label, y, index = spec
    before = base + ROW * (len(lines) - 1)
    seed(desktop, bookmarks, lines, left, before, label)
    start_drag(desktop)
    ease(
        desktop,
        lambda frame: bottom(frame, left),
        before,
        before + ROW,
        over(desktop, (left + EDGE, y)),
        label,
        shot=f"pin-gap-{label}",
    )
    # Release only once the gap is open and idle: the compositor has the accepted drop target.
    settled(desktop, SIDEBAR)
    after = release(desktop, bookmarks, label)
    added = [line for line in after if line not in lines]
    assert len(added) == 1 and added[0].startswith(desktop.home.as_uri() + "/"), (label, after)
    assert after == lines[:index] + added + lines[index:], (label, after)
    settle(desktop, left, before + ROW, f"{label} landing")

    return added[0]


def cancel(desktop, bookmarks, lines, y, left, base):
    """Leaving the sidebar and Escape both close the gap and pin nothing."""
    before = base + ROW * (len(lines) - 1)
    seed(desktop, bookmarks, lines, left, before, "cancel")
    saved = bookmarks.read_bytes()
    start_drag(desktop)
    point = (left + EDGE, y)

    def gap(frame):
        return bottom(frame, left)

    ease(desktop, gap, before, before + ROW, over(desktop, point), "leave: open")
    ease(desktop, gap, before + ROW, before, over(desktop, LIST), "leave: close", count=1)
    ease(desktop, gap, before, before + ROW, over(desktop, point), "escape: reopen", count=1)
    ease(
        desktop,
        gap,
        before + ROW,
        before,
        lambda: desktop.key("Escape"),
        "escape: close",
        count=1,
        shot="pin-gap-cancelled",
    )
    desktop.pointer("button left up")
    assert bookmarks.read_bytes() == saved, "a cancelled drag changed the bookmarks"


def refuse(desktop, bookmarks, lines, y, left, base):
    """A folder that is already bookmarked opens no gap and pins nothing."""
    before = base + ROW * (len(lines) - 1)
    seed(desktop, bookmarks, lines, left, before, "bookmarked")
    saved = bookmarks.read_bytes()
    start_drag(desktop)
    desktop.pointer(f"move {left + EDGE} {y}")
    time.sleep(0.8)
    frame = desktop.until_frame(lambda _: True)
    assert near(bottom(frame, left), before), "an already bookmarked folder opened a gap"
    desktop.key("Escape")
    desktop.pointer("button left up")
    assert bookmarks.read_bytes() == saved, "an already bookmarked folder was pinned again"


def reorder(desktop, bookmarks, lines, left, base):
    seed(desktop, bookmarks, lines, left, base + ROW, "reorder")
    rest = desktop.until_frame(lambda frame: top(frame, left) is not None)
    first = top(rest, left)
    x = left + 83
    end = base + ROW

    def heading(frame):
        # The Devices heading and everything below keep their place; no row may reach them.
        return tuple(y for y in range(end - 86, end - 58) if lit(frame, left + 20, left + 140, y))

    steady = heading(rest)

    def moving(frame):
        assert near(bottom(frame, left), end), "the section height changed while reordering"
        assert heading(frame) == steady, "a row overlapped the Devices heading while reordering"

        return top(frame, left)

    desktop.pointer(f"move {x} 262", "button left down", f"move {x} 270")
    ease(
        desktop,
        moving,
        first + ROW,
        first,
        over(desktop, (x, 312)),
        "reorder",
        shot="reorder-gap",
    )
    assert release(desktop, bookmarks, "reorder") == lines[::-1], "reorder saved the wrong order"


def pin_by_drag(desktop, bookmarks, contents, left):
    """Run the pin and reorder cases, leaving `contents` as the bookmarks."""
    desktop.step("pin a folder by dragging it into Bookmarks, with an eased gap")
    pictures = f"{(desktop.home / 'Pictures').as_uri()} Pictures"
    two = [*contents.decode().splitlines(), pictures]
    base = bottom(desktop.until_frame(lambda frame: bottom(frame, left) is not None), left)
    # The Devices heading row for no bookmarks, and the seam between the two rows.
    heading = 299 - ROW

    pin(desktop, bookmarks, [], ("empty", heading, 0), left, base)
    pin(desktop, bookmarks, two, ("bottom", heading + 2 * ROW, 2), left, base)
    added = pin(desktop, bookmarks, two, ("between", 281, 1), left, base)
    cancel(desktop, bookmarks, two, 281, left, base)
    refuse(desktop, bookmarks, [*two, added], heading + 3 * ROW, left, base)
    desktop.step("reorder bookmarks with the same gap")
    reorder(desktop, bookmarks, two, left, base)
    bookmarks.write_bytes(contents)
    settle(desktop, left, base, "bookmarks restored")
