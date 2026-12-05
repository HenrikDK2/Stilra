"""Client cursor images in captures, on the KMS cursor plane and from dma-bufs.

`proto-cursor-surface` sets client cursor surfaces (4x3 red, hotspot 1,2; steps
`grow`, `big`, `dma`) on a 320 by 240 headless output."""

import subprocess as sp

from capture_cursor_flow import move
from capture_flow import FULL, Capture
from dmabuf_flow import available
from flow_session import HELPER, line, session
from geometry_flow import client, cursor_trace, step
from kms_scanout_flow import requests
from planes_flow import plans

HOTSPOT = (1, 2)
CENTER = (160, 120)


def paint(base, size, at, rgb):
    """`base` RGB frame with a solid `size` rectangle at `at`."""
    pixels = bytearray(base)

    for y in range(at[1], at[1] + size[1]):
        for x in range(at[0], at[0] + size[0]):
            offset = (y * 320 + x) * 3
            pixels[offset : offset + 3] = bytes(rgb)

    return bytes(pixels)


def shown_cursor(s):
    """A cursor client with its 4x3 red surface shown at the center of the output."""
    process = client(s, "proto-cursor-surface", "cursor ready")
    move(s, *CENTER)
    line(process.stderr, b"cursor set")

    return process


def capture_cursor_client():
    """Embedded cursor: the client's cursor surface pixels at pointer minus hotspot,
    redrawn when the client changes the surface."""
    with session() as s:
        cursor = shown_cursor(s)
        origin = (CENTER[0] - HOTSPOT[0], CENTER[1] - HOTSPOT[1])
        capture = Capture(s, "capture-cursor")
        capture.request()
        rects, pixels = capture.frame()
        assert rects == FULL, rects
        composed = s.pixels()
        assert pixels == paint(composed, (4, 3), origin, (255, 0, 0))

        # A new image at the same place damages old and new rectangles (the 6x6 holds the 4x3).
        capture.request()
        step(cursor, "grow")
        rects, pixels = capture.frame()
        assert rects == "159,118,6,6", rects
        assert pixels == paint(composed, (6, 6), origin, (0, 0, 255))

        cursor.stdin.close()
        assert cursor.wait() == 0
        capture.stop()
        s.finish()


def capture_cursor_client_session():
    """Cursor session: the client image's hotspot, position and pixels."""
    with session() as s:
        cursor = shown_cursor(s)
        out = s.path / "cursor"
        watcher = s.process([HELPER, "cursor-session", str(out)], stdin=sp.PIPE, stderr=sp.PIPE)

        def command(text):
            watcher.stdin.write(f"{text}\n".encode())
            watcher.stdin.flush()

        command("w 160 120")
        reported = [line(watcher.stderr, b"^cursor ").strip() for _ in range(4)]
        events = [row for row in reported if row != b"cursor ready 4 3"]
        want = [b"cursor enter", b"cursor hotspot 1 2", b"cursor position 160 120"]
        assert events == want, events

        command("f")
        line(watcher.stderr, b"captured 1 ")
        red = bytes([0, 0, 255, 255])
        assert out.read_bytes() == red * 12

        command("x")
        assert watcher.wait() == 0
        cursor.stdin.close()
        assert cursor.wait() == 0
        s.finish()


def kms_cursor_plane():
    """The fake KMS cursor plane buffer has the device cursor size; a cursor larger
    than it leaves the plane for software composition, a smaller one returns."""
    with session("--planes", "default,cursor=128", "--kms-fake", "default") as s:
        cursor = shown_cursor(s)
        step(cursor, "grow")
        step(cursor, "big")
        step(cursor, "grow")
        cursor.stdin.close()
        assert cursor.wait() == 0
        trace = s.finish()

    # The plane buffer is the device size (128), not the 4x3 image size.
    sent = [planes["cursor"] for _, planes in requests(trace)]
    shown = [plane for plane in sent if plane.get("FB_ID") != "0"]
    assert shown[0]["SRC_W"] == str(128 << 16), shown[0]
    assert (shown[0]["CRTC_W"], shown[0]["CRTC_H"]) == ("128", "128"), shown[0]

    # 4x3, 6x6, then 300x300 composed in software (plane off), then 6x6 on the plane again.
    paths = [plan["cursor"] for plan in plans(trace)]
    assert paths == ["plane", "plane", "compose", "plane", "plane"], paths
    detached = [i for i, plane in enumerate(sent) if plane["FB_ID"] == "0"]
    assert len(detached) == 1, sent
    off = detached[0]
    assert 0 < off < len(sent) - 1 and sent[off]["CRTC_ID"] == "0", sent

    # Both small client images use the same hotspot. Closing the client
    # restores the arrow at the pointer, which is still at the center.
    client_origin = (CENTER[0] - HOTSPOT[0], CENTER[1] - HOTSPOT[1])

    for plane, origin in (
        (sent[off - 1], client_origin),
        (sent[off + 1], client_origin),
        (sent[-1], CENTER),
    ):
        assert plane["FB_ID"] != "0" and plane["CRTC_ID"] != "0", plane
        assert (int(plane["CRTC_X"]), int(plane["CRTC_Y"])) == origin, plane


def dmabuf_cursor(env=None):
    """A linear dma-buf cursor surface shows its pixels."""
    if not available():
        return

    with session(env=env) as s:
        cursor = shown_cursor(s)
        step(cursor, "dma")
        cursor.stdin.close()
        assert cursor.wait() == 0
        shown = cursor_trace(s)

    assert shown[-1] == "size=32x32 hotspot=1,2 pixel=ff808080", shown


def named_flows():
    return {
        "capture-cursor-client": capture_cursor_client,
        "capture-cursor-client-session": capture_cursor_client_session,
        "kms-cursor-plane": kms_cursor_plane,
        "cursor-dmabuf": dmabuf_cursor,
        "cursor-gpu-dmabuf": lambda: dmabuf_cursor(
            {"WM_COPY_FLOW_NODE": "0", "VK_LOADER_LAYERS_DISABLE": "*"}
        ),
    }
