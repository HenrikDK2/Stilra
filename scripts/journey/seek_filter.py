"""Keep Seek's selected top row steady while typing leaves the same item on top."""

import shutil
import subprocess
import time
from contextlib import contextmanager

from seek import SEEK, mark, pixel, position
from visuals import BLUE, deadline, first_map


def shown(frame):
    """Seek's popover covers the pixel just inside its top edge."""
    return frame.pixel(frame.width // 2, position(frame, 0, 0)[1] + 3) != BLUE


def top_row(frame):
    left, top = position(frame, 12, 71)
    right, bottom = position(frame, 548, 125)

    return frame.crop(left, top, right - left, bottom - top)


@contextmanager
def animated_seek(desktop):
    """Run Seek with its motion on, so a replayed appear or resize animation shows in frames."""
    seek = shutil.which("stilra-seek", path=desktop.env["PATH"])
    assert seek is not None
    started = time.monotonic_ns()
    process = subprocess.Popen([seek], env=dict(desktop.env, WM_TEST_ANIMATIONS="on"))

    try:
        first_map(desktop, SEEK, started)
        yield
    finally:
        process.terminate()
        process.wait(timeout=10)


def steady_selection(desktop, shade):
    desktop.step("keep the selected top row steady while typing leaves the same item on top")

    with deadline("Seek did not keep its selection steady while filtering", seconds=10):
        with animated_seek(desktop):
            desktop.text("fire")
            desktop.until_frame(lambda frame: mark(frame) and pixel(frame, 38, 98) == shade)
            time.sleep(0.4)  # the appear animation has finished
            settled = top_row(desktop.until_frame(lambda _: True))
            seen = []

            def steady(frame):
                if not shown(frame):
                    return True

                seen.append(frame)
                assert mark(frame), "the selection highlight vanished between keystrokes"
                assert top_row(frame).max_difference(settled) <= 2, "the top row flashed"

                return False

            def type_on():
                # Firefox stays on top for firef, firefo and firefox.
                for letter in "fox":
                    desktop.key(letter)
                    time.sleep(0.3)

                desktop.key("Escape")

            desktop.until_frame(steady, trigger=type_on)
            assert len(seen) >= 3, f"too few frames recorded between keystrokes: {len(seen)}"
