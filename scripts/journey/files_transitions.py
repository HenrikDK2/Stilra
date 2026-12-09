"""Observe eased control states mid-animation instead of only their end states."""

import time

from files_compress import SCALE, card_point
from visuals import deadline


def level(frame, x, y):
    """Brightness of one pixel; strictly between two levels means mid-transition."""
    return sum(frame.pixel(x, y))


def press_ease(desktop):
    """Press the dialog's primary button and see frames between rest and fully pressed.

    The release happens outside the button, so the press is cancelled and nothing activates.
    """
    x, y = (round(v) for v in card_point(356, 157))
    probe = tuple(round(v) for v in card_point(330, 148))
    desktop.pointer(f"move {x} {y}")
    time.sleep(0.6)
    rest = level(desktop.until_frame(lambda _: True), *probe)
    seen = []

    def settled(frame):
        seen.append(level(frame, *probe))

        return len(seen) > 2 and seen[-1] == seen[-2] and seen[-1] != rest

    with deadline("pressed button never settled"):
        desktop.until_frame(settled, trigger=lambda: desktop.pointer("button left down"))

    final = seen[-1]
    low, high = sorted((rest, final))
    middle = [value for value in seen if low < value < high]
    assert middle, f"press jumped from {rest} to {final} without an in-between frame: {seen}"
    desktop.pointer(f"move {x} {y - 120}", "button left up")
    time.sleep(0.3)


def size_fade(desktop, folder):
    """A file appearing later gets its size faded in, never popped in.

    The size cell is watched from the moment the file is created; a fade shows at least
    four distinct renderings (nothing, bare row, partial strengths, final), a pop only three.
    """
    from files_compress import FACTOR, PITCH, ROW

    x = round(1010 * FACTOR)
    y = ROW[1] + PITCH * 2 + round(10 * FACTOR) - round(18 * FACTOR)
    zone = (x, y, round(70 * FACTOR), round(36 * FACTOR))
    blank = desktop.until_frame(lambda _: True).crop(*zone)
    seen = []

    def fading(frame):
        seen.append(frame.crop(*zone).max_difference(blank))

        # Nothing, the bare row and the final size are three renderings; a fade adds more.
        return len(set(seen)) >= 4

    def create():
        (folder / "zz.txt").write_bytes(bytes(2048))

    try:
        with deadline("the new size popped in without intermediate frames"):
            desktop.until_frame(fading, trigger=create)
    except AssertionError as error:
        error.add_note(f"size cell differences per frame: {seen}")
        raise


def zone_level(frame, zone):
    """Summed brightness of a zone; fine enough to tell faint tints apart."""
    return sum(frame.crop(*zone).data)


def watch_level(desktop, zone, trigger, what):
    """Run `trigger`; require four renderings: both ends and two between (lavapipe: ~3 frames)."""
    desktop.until_frame(lambda _: True)
    seen = []

    def eased(frame):
        seen.append(zone_level(frame, zone))

        return len(set(seen)) >= 4

    try:
        with deadline(f"{what} snapped without intermediate frames"):
            desktop.until_frame(eased, trigger=trigger)
    except AssertionError as error:
        error.add_note(f"zone levels per frame: {seen}")
        raise

    time.sleep(0.5)


def checkbox_ease(desktop, left, top, x, y):
    """Click the checkbox at dialog point (x, y): its fill passes through at least three
    in-between renderings."""
    x, y = left + round(x * SCALE), top + round(y * SCALE)
    desktop.pointer(f"move {x} {y}")
    time.sleep(0.6)
    watch_level(
        desktop,
        (x - 12, y - 12, 12, 12),
        lambda: desktop.pointer("button left down", "button left up"),
        "checkbox fill",
    )


def dialog_origin(frame):
    """Top-left of the centered Properties window, found by its border in the empty list area."""
    background = frame.pixel(1000, 860)
    left = next(x for x in range(1000, 400, -1) if frame.pixel(x, 860) != background)
    top = next(y for y in range(860, 0, -1) if frame.pixel(left + 5, y) != background)

    return left + 1, top + 1


def properties_ease(desktop, trace, row):
    """Toggle the Permissions checkbox of the folder in `row` and see it ease; then close."""
    from files_compress import ROW
    from files_properties_window import open_properties

    desktop.pointer(f"move {ROW[0]} {row}", "button left down", "button left up")
    open_properties(desktop)
    desktop.key("Ctrl+Tab")
    trace(b"files-properties-frame tab=Permissions")

    time.sleep(0.8)

    with deadline("Properties did not render the Permissions tab"):
        frame = desktop.until_frame(lambda _: True)

    checkbox_ease(desktop, *dialog_origin(frame), 42, 534)
    desktop.key("Escape")
    trace(b"files-keyboard-main")


def dropdown_ease(desktop):
    """Open and close the compress suffix list: the trigger's fill eases both ways."""
    x, y = (round(v) for v in card_point(420 - 16 - 48, 88))
    left, top = (round(v) for v in card_point(310, 76))
    zone = (left, top, round(36 * SCALE), round(24 * SCALE))
    pointer = lambda: desktop.pointer(f"move {x} {y}", "button left down", "button left up")
    watch_level(desktop, zone, pointer, "dropdown open fill")
    leave = lambda: (desktop.pointer(f"move {x} {y - 200}"), desktop.key("Escape"))
    watch_level(desktop, zone, leave, "dropdown close fill")


def distinct_renderings(desktop, zones, trigger):
    """Wait until every zone has shown rest, final and an in-between rendering after `trigger`."""
    seen = [{bytes(desktop.until_frame(lambda _: True).crop(*zone).data)} for zone in zones]
    counts = []

    def watching(frame):
        for renderings, zone in zip(seen, zones, strict=True):
            renderings.add(bytes(frame.crop(*zone).data))

        counts.append([len(renderings) for renderings in seen])

        return all(count >= 3 for count in counts[-1])

    try:
        with deadline("a state change snapped without intermediate frames"):
            desktop.until_frame(watching, trigger=trigger)
    except AssertionError as error:
        error.add_note(f"distinct renderings per frame, per zone: {counts}")
        raise


def navigation_ease(desktop):
    """Going up selects Home and enables Back; both ease instead of snapping.

    The pointer stays on the list so hover tints never enter the watched zones.
    """
    from files_compress import PITCH, ROW, SCALE

    left = 82
    sidebar = (left, round(52 * SCALE), round(240 * SCALE), round(300 * SCALE))
    back = (left + round(8 * SCALE), round(8 * SCALE), round(36 * SCALE), round(36 * SCALE))
    desktop.pointer(f"move {ROW[0]} {ROW[1] + PITCH * 4}")
    time.sleep(0.4)
    distinct_renderings(desktop, (sidebar, back), lambda: desktop.key("alt+Up"))
