"""Y'CbCr dma-buf surfaces: decode matrix, range and formats against a float reference."""

import subprocess as sp

from dmabuf_flow import available
from flow_session import HELPER, line, session

# Client quadrant codes (8-bit Y, Cb, Cr) and where each shows in the frame:
# the buffer sits at (2, 2) inside the window border.
QUADRANTS = {
    (82, 62): (180, 100, 160),
    (242, 62): (60, 140, 90),
    (82, 182): (16, 128, 128),
    (242, 182): (250, 90, 240),
}

LUMA_WEIGHTS = {"bt601": (0.299, 0.114), "bt709": (0.2126, 0.0722), "bt2020": (0.2627, 0.0593)}


def reference(matrix, full, codes):
    """Electrical RGB 0..255 for 8-bit `codes`, H.273 matrices, clamped."""
    kr, kb = LUMA_WEIGHTS[matrix]
    kg = 1 - kr - kb
    y, cb, cr = codes

    if full:
        y, cb, cr = y / 255, (cb - 128) / 255, (cr - 128) / 255
    else:
        y, cb, cr = (y - 16) / 219, (cb - 128) / 224, (cr - 128) / 224

    r = y + 2 * (1 - kr) * cr
    b = y + 2 * (1 - kb) * cb
    g = (y - kr * r - kb * b) / kg

    return tuple(min(255, max(0, round(v * 255))) for v in (r, g, b))


def show(s, spec, matrix, full, tolerance=1, replace=None, reconvert=None):
    """Runs a client with `spec` and checks each quadrant. Then re-attaches with
    `replace`, or switches to `reconvert` without attaching."""
    p = s.process([HELPER, "95", f"dma-yuv:{spec}"], stdin=sp.PIPE, stderr=sp.PIPE)
    line(p.stderr, b"dma commit")
    line(p.stderr, b"dma frame")
    frame = s.frame()
    expect(frame, matrix, full, tolerance)

    if spec.endswith((":t4", ":t5")):
        # First luma row in the lower half lies midway between the two chroma rows.
        want = reference(matrix, full, (16, 114, 144))
        got = frame.pixel(82, 122)
        assert all(abs(a - b) <= tolerance for a, b in zip(got, want)), (got, want)

    if replace:
        p.stdin.write(b"r")
        p.stdin.flush()
        line(p.stderr, b"dma replaced")
        expect(s.frame(), *replace, tolerance)

    if reconvert:
        p.stdin.write(b"c")
        p.stdin.flush()
        line(p.stderr, b"dma reconverted")
        expect(s.frame(), *reconvert, tolerance)

    p.stdin.write(b"x")
    p.stdin.flush()
    assert p.wait() == 0


def expect(frame, matrix, full, tolerance):
    for (x, y), codes in QUADRANTS.items():
        want = reference(matrix, full, codes)
        got = frame.pixel(x, y)
        assert all(abs(a - b) <= tolerance for a, b in zip(got, want)), (
            matrix,
            full,
            (x, y),
            got,
            want,
        )


def yuv_matrix_range():
    """NV12 follows the surface's matrix and range; changing them re-decodes the same
    buffer, with or without attaching it again."""
    if not available():
        return

    with session() as s:
        show(s, "nv12:bt709:limited", "bt709", False, reconvert=("bt601", True))
        show(s, "nv12:bt601:full", "bt601", True)
        # Unset representation: limited-range video; a 240-row buffer is standard definition.
        show(s, "nv12:none:limited", "bt601", False)
        show(s, "nv12:bt2020:limited", "bt2020", False, replace=("bt601", True))
        rows = s.finish()

    assert any(row[0] == "dmabuf" and "fmt=NV12" in row for row in rows), rows[:5]


def yuv_formats():
    """P010 (10-bit), YUYV (4:2:2) and three-plane YU12, also with each plane in its own
    dma-buf, decode like NV12."""
    if not available():
        return

    with session() as s:
        show(s, "p010:bt2020:limited", "bt2020", False, tolerance=2)
        show(s, "yuyv:bt709:limited", "bt709", False)
        show(s, "yu12:bt601:limited:t2", "bt601", False)
        show(s, "yu12+d:bt709:limited", "bt709", False)
        s.finish()


def yuv_gpu_memory():
    """Y'CbCr buffers the CPU cannot map (udmabufs read as GPU memory) are never
    refused: the device copies their planes, the CPU decodes the copy. A new
    representation alone converts again."""
    if not available():
        return

    # Lavapipe copies; udmabufs then count as GPU memory.
    env = {"WM_COPY_FLOW_NODE": "0", "VK_LOADER_LAYERS_DISABLE": "*"}

    with session(env=env) as s:
        show(s, "nv12:bt709:limited", "bt709", False, reconvert=("bt601", True))
        show(s, "p010:bt2020:limited", "bt2020", False, tolerance=2)
        show(s, "yuyv:bt709:limited", "bt709", False)
        # Planes in separate dma-bufs: lavapipe sizes each plane of a disjoint
        # image like the whole image, so the copy fails; the client lives on.
        p = s.process([HELPER, "95", "dma-yuv:nv12+d:bt709:limited"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(p.stderr, b"dma frame")
        p.stdin.write(b"x")
        p.stdin.flush()
        assert p.wait() == 0
        rows = s.finish()

    imports = [row for row in rows if row[0] == "dmabuf"]
    assert imports and all("path=gpu-needed" in row for row in imports), imports[:5]


def yuv_overlays():
    """Scan both semiplanar formats, then compose when the range changes."""
    if not available():
        return

    from kms_scanout_flow import requests

    for fmt in ("nv12", "p010"):
        with session("--planes", "default", "--kms-fake", "default") as s:
            client = s.process(
                [HELPER, "95", f"dma-yuv:{fmt}:bt601:limited"], stdin=sp.PIPE, stderr=sp.PIPE
            )
            line(client.stderr, b"dma frame")
            client.stdin.write(b"c")
            client.stdin.flush()
            line(client.stderr, b"dma reconverted")
            expect(s.frame(), "bt601", True, 2)
            client.stdin.write(b"x")
            client.stdin.flush()
            assert client.wait() == 0
            sent = requests(s.finish())

        assert any(p["overlay0"]["FB_ID"] != "0" for _, p in sent), sent
        assert sent[-1][1]["overlay0"]["FB_ID"] == "0", sent


FLOWS = (yuv_matrix_range, yuv_formats, yuv_gpu_memory, yuv_overlays)
