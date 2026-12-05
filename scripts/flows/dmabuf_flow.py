"""Linux DMA-BUF v4 protocol and software import flows."""

import fcntl
import os
import struct
import subprocess as sp
from pathlib import Path

from flow_session import HELPER, line, session
from layout_flow import FOCUS


def available():
    if os.access("/dev/udmabuf", os.R_OK | os.W_OK):
        return True

    print("SKIP dma-buf import: /dev/udmabuf unavailable", flush=True)

    return False


def feedback(s):
    p = s.process([HELPER, "95", "dma-feedback"], stderr=sp.PIPE)
    events = p.communicate()[1].splitlines()
    assert p.returncode == 0, events

    for event in (b"table", b"main", b"target", b"formats", b"tranche", b"done"):
        assert events.count(event) == 2, events


def dmabuf_feedback():
    with session() as s:
        feedback(s)
        s.finish()


def dmabuf_errors():
    if not available():
        return

    with session() as s:
        for case in (
            "index",
            "repeat",
            "mod",
            "empty",
            "extra",
            "used",
            "format",
            "size",
            "offset",
            "stride",
            "flags",
        ):
            p = s.process([HELPER, "95", f"dma-{case}"], stderr=sp.PIPE)
            events = p.communicate()[1]
            assert p.returncode == 0, (case, events)

        s.finish()


def pixels(s, fence=None, signal=None):
    mode = "dma-fence" if fence is not None else "dma-pixels"
    p = s.process([HELPER, "95", mode], stdin=sp.PIPE, stdout=fence, stderr=sp.PIPE)
    line(p.stderr, b"dma commit")

    if signal:
        # A registry bind and two feedback sequences finish behind the held fence.
        feedback(s)
        s.pixels((16, 16, 95))
        signal()

    line(p.stderr, b"dma frame")
    frame = s.frame()

    for y in range(236):
        expected = b"".join(bytes((95, y, (320 * y + x) % 256)) for x in range(316))
        assert frame.crop(2, y + 2, 316, 1).data == expected, y

    p.stdin.write(b"r")
    p.stdin.flush()
    line(p.stderr, b"buffer released")
    line(p.stderr, b"dma replaced")
    s.pixels((12, 12, bytes((23, 22, 21))), (13, 12, bytes((95, 10, 139))))
    p.stdin.write(b"x")
    p.stdin.flush()

    if mode == "dma-pixels":
        line(p.stderr, b"shm patch shown")
        s.pixels((2, 22, bytes((3, 2, 1))), (12, 12, bytes((23, 22, 21))))
        p.stdin.write(b"x")
        p.stdin.flush()

    assert p.wait() == 0
    trace = s.finish()
    assert any(
        row[0] == "dmabuf" and row[2:] == ["fmt=XR24", "mod=0x0", "exporter=udmabuf", "path=cpu"]
        for row in trace
    )


def dmabuf_pixels():
    if available():
        with session() as s:
            pixels(s)


def dmabuf_direct():
    """A fullscreen output-sized udmabuf presents directly; leaving fullscreen composes it."""
    if not available():
        return

    with session() as s:
        p = s.process([HELPER, "95", "dma-fullscreen"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(p.stderr, b"dma frame")
        frame = s.frame()

        for y in range(240):
            expected = b"".join(bytes((95, y, (320 * y + x) % 256)) for x in range(320))
            assert frame.crop(0, y, 320, 1).data == expected, y

        # The replacement is black except one pixel; direct present shows all of it.
        p.stdin.write(b"r")
        p.stdin.flush()
        line(p.stderr, b"dma replaced")
        s.pixels((10, 10, bytes((23, 22, 21))), (11, 10, 0))

        # The tiled window is composed from the held buffer, which wm copies only now.
        s.send("Super+f")
        s.pixels((12, 12, bytes((23, 22, 21))), (13, 12, 0), (0, 0, FOCUS))
        p.stdin.write(b"x")
        p.stdin.flush()
        assert p.wait() == 0

        trace = s.finish()
        # Both dma-buf commits land while the fullscreen window presents directly.
        fullscreen = next(i for i, row in enumerate(trace) if row[0] == "fullscreen")
        events = [
            row[1] if row[0] == "present" else row[0]
            for row in trace[fullscreen:]
            if row[0] in ("present", "dmabuf")
        ]
        assert events[:4] == ["path=direct", "dmabuf", "dmabuf", "path=compose"], events


def dmabuf_disconnect():
    if not available():
        return

    with session() as s:
        observer = s.client(61)
        client = s.process([HELPER, "95", "dma-disconnect"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(client.stderr, b"dma live")

        def dma_inodes(pid):
            for path in Path(f"/proc/{pid}/fd").iterdir():
                try:
                    if path.readlink() == Path("/dmabuf:"):
                        yield path.stat().st_ino
                except FileNotFoundError:
                    continue

        client_inodes = set(dma_inodes(client.pid))
        assert sum(inode in client_inodes for inode in dma_inodes(s.wm.pid)) >= 2
        client.stdin.write(b"x")
        client.stdin.flush()
        assert client.wait() == 0
        line(observer.stderr, b"entered")
        assert client_inodes.isdisjoint(dma_inodes(s.wm.pid))
        s.finish()


def sw_sync():
    """The sw_sync timeline device, or None (printing a skip) when it is unavailable."""
    path = next(
        (
            p
            for p in (Path("/dev/sw_sync"), Path("/sys/kernel/debug/sync/sw_sync"))
            if os.access(p, os.R_OK | os.W_OK)
        ),
        None,
    )

    if path is None:
        print("SKIP unsignaled sync_file: sw_sync unavailable", flush=True)

    return path


def unsignaled_fence(timeline):
    """A sync_file fd on `timeline` that signals at `signal_fence(timeline)`."""
    request = bytearray(struct.pack("I32si", 1, b"wm-flow", -1))
    fcntl.ioctl(timeline, 0xC0285700, request)

    return struct.unpack_from("i", request, 36)[0]


def signal_fence(timeline):
    fcntl.ioctl(timeline, 0x40045701, struct.pack("I", 1))


def dmabuf_fence():
    if not available():
        return

    path = sw_sync()

    if path is None:
        return

    with path.open("r+b", buffering=0) as timeline, session() as s:
        fd = unsignaled_fence(timeline)

        try:
            pixels(s, fd, lambda: signal_fence(timeline))
        finally:
            os.close(fd)


# Registered by session-smoke in this order.
FLOWS = (
    dmabuf_feedback,
    dmabuf_errors,
    dmabuf_pixels,
    dmabuf_direct,
    dmabuf_disconnect,
    dmabuf_fence,
)
