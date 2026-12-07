"""Blocking inotify reads for private script sessions."""

import ctypes
import os
import select
import struct
import time

CREATE = 0x100
MODIFY = 0x2
CLOSE_WRITE = 0x8
MOVED_TO = 0x80
MOVED_FROM = 0x40
DELETE = 0x200
HEADER = struct.Struct("iIII")


class DirectoryEvents:
    """Watch a directory within a context and yield event names as bytes.

    Example: with DirectoryEvents(path.parent, MOVED_TO) as events:
                 names = events.names(timeout=2)
                 # Trigger the rename, then consume names.
                 assert next(names) == os.fsencode(path.name)
    """

    def __init__(self, directory, mask):
        self.directory = directory
        self.mask = mask

    def __enter__(self):
        libc = ctypes.CDLL(None, use_errno=True)
        fd = libc.inotify_init1(os.O_CLOEXEC)

        if fd < 0:
            raise OSError(ctypes.get_errno(), "inotify_init1")

        try:
            if libc.inotify_add_watch(fd, os.fsencode(self.directory), self.mask) < 0:
                raise OSError(ctypes.get_errno(), "inotify_add_watch")
        except BaseException:
            os.close(fd)
            raise

        self.fd = fd

        return self

    def __exit__(self, *exc):
        os.close(self.fd)

    def names(self, *, timeout=None):
        """Yield names until closed, or stop when the optional budget expires."""
        deadline = None if timeout is None else time.monotonic() + timeout

        while True:
            if deadline is not None:
                remaining = deadline - time.monotonic()

                if remaining <= 0 or not select.select([self.fd], [], [], remaining)[0]:
                    return

            batch = os.read(self.fd, 4096)
            offset = 0

            while offset < len(batch):
                _, _, _, length = HEADER.unpack_from(batch, offset)
                offset += HEADER.size
                name = batch[offset : offset + length].rstrip(b"\0")
                offset += length
                yield name
