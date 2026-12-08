"""Keep the headless frame recorder from filling the sandbox tmpfs.

`WM_TEST_ANIMATION_FRAMES` receives one PPM (about 6 MB) for every completed frame and
nothing deletes them, so a long case such as `windows` held gigabytes of RAM-backed files
and the cgroup killed the session. Consumers only read a frame right after it is renamed
into place or take the newest one, so older frames are dead weight.
"""

import threading
import time
from contextlib import contextmanager
from pathlib import Path

KEEP = 4
MIN_AGE_S = 3.0
PERIOD_S = 0.5


def prune(directory, keep=KEEP, min_age=MIN_AGE_S, now=None):
    now = time.time() if now is None else now
    frames = sorted(Path(directory).glob("*.ppm"))

    for path in frames[:-keep]:
        try:
            if now - path.stat().st_mtime >= min_age:
                path.unlink()
        except FileNotFoundError:
            pass


@contextmanager
def pruning(directory):
    stop = threading.Event()

    def loop():
        while not stop.wait(PERIOD_S):
            prune(directory)

    thread = threading.Thread(target=loop, name="frame-prune", daemon=True)
    thread.start()

    try:
        yield
    finally:
        stop.set()
        thread.join()
