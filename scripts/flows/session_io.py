"""Wait for the compositor's atomic rename of a completed PPM."""

import os
import signal
import sys
import time
from contextlib import contextmanager
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "lib"))
from directory_events import CREATE, MODIFY, MOVED_TO, DirectoryEvents


timings = None


def log_lines(path, stack):
    """Follow complete lines in a private append-only fixture log."""
    path.parent.mkdir(parents=True, exist_ok=True)
    watch = stack.enter_context(DirectoryEvents(path.parent, CREATE | MODIFY))
    filename = os.fsencode(path.name)
    changes = (name for name in watch.names() if name == filename)

    # Watch before opening or reading so writes between reads cannot be missed.
    while not path.exists():
        next(changes)

    stream = stack.enter_context(path.open("rb"))
    pending = b""

    while True:
        pending += stream.readline()

        if pending.endswith(b"\n"):
            yield pending
            pending = b""
        else:
            next(changes)


@contextmanager
def phase(name):
    """Track exclusive wall time for a shared operation when phases are enabled."""
    if timings is None or name is None or (name == "first_frame" and name in timings):
        yield

        return

    start = time.monotonic()
    before = sum(timings.values())

    try:
        yield
    finally:
        exclusive = time.monotonic() - start - (sum(timings.values()) - before)
        timings[name] = timings.get(name, 0) + exclusive


@phase("first_frame")
def dump_frame(pidfd, path):
    path = Path(path)

    with DirectoryEvents(path.parent, MOVED_TO) as events:
        signal.pidfd_send_signal(pidfd, signal.SIGUSR1)

        for name in events.names():
            if name == os.fsencode(path.name):
                return path.read_bytes()


def recorded_frames(directory):
    """Yield PPM frames from a watch registered before returning the iterator."""
    frames = _renamed_frames(Path(directory))
    next(frames)

    return frames


def _renamed_frames(directory):
    with DirectoryEvents(directory, MOVED_TO) as events:
        # Prime the generator so close() also works before the first frame.
        yield

        names = events.names()

        while True:
            with phase("first_frame"):
                name = next(names)

            if name.endswith(b".ppm"):
                yield (directory / os.fsdecode(name)).read_bytes()
