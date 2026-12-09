"""Observe eased control states mid-animation instead of only their end states."""

import time

from files_compress import card_point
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
