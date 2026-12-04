"""Wait for the compositor's atomic rename of a completed PPM."""

import ctypes
import os
import signal
import struct
from pathlib import Path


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
