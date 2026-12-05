"""Wait for the compositor's atomic rename of a completed PPM."""

import ctypes
import os
import signal
import struct
import time
from contextlib import contextmanager
from pathlib import Path


timings = None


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
    libc = ctypes.CDLL(None, use_errno=True)
    fd = libc.inotify_init1(os.O_CLOEXEC)

    if fd < 0:
        raise OSError(ctypes.get_errno(), "inotify_init1")

    try:
        if libc.inotify_add_watch(fd, os.fsencode(path.parent), 0x80) < 0:
            raise OSError(ctypes.get_errno(), "inotify_add_watch")

        signal.pidfd_send_signal(pidfd, signal.SIGUSR1)

        while True:
            batch = os.read(fd, 4096)
            offset = 0

            while offset < len(batch):
                _, _, _, length = struct.unpack_from("iIII", batch, offset)
                offset += 16
                name = batch[offset : offset + length].rstrip(b"\0")

                if name == os.fsencode(path.name):
                    return path.read_bytes()

                offset += length
    finally:
        os.close(fd)


def recorded_frames(directory):
    """An iterator over each PPM wm renames into `directory` (`WM_TEST_ANIMATION_FRAMES`).

    The watch starts at the call, so call it before the frames of interest can be written.
    """
    libc = ctypes.CDLL(None, use_errno=True)
    fd = libc.inotify_init1(os.O_CLOEXEC)

    if fd < 0:
        raise OSError(ctypes.get_errno(), "inotify_init1")

    # IN_MOVED_TO: wm writes each frame to a temporary name, then renames it.
    if libc.inotify_add_watch(fd, os.fsencode(directory), 0x80) < 0:
        error = OSError(ctypes.get_errno(), "inotify_add_watch")
        os.close(fd)
        raise error

    return _renamed_frames(fd, Path(directory))


def _renamed_frames(fd, directory):
    try:
        while True:
            with phase("first_frame"):
                batch = os.read(fd, 4096)

            offset = 0

            while offset < len(batch):
                _, _, _, length = struct.unpack_from("iIII", batch, offset)
                offset += 16
                name = batch[offset : offset + length].rstrip(b"\0")
                offset += length

                if name.endswith(b".ppm"):
                    yield (directory / os.fsdecode(name)).read_bytes()
    finally:
        os.close(fd)
