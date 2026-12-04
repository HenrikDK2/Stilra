"""Verify headless SDR and PQ output using a damaged client patch."""

import os
from pathlib import Path
import struct
import subprocess as sp

from flow_session import HELPER, line, session
from session_io import dump_frame


def clipped_shm():
    with session(config="") as s:
        client = s.process([HELPER, "0", "tiled-patch"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(client.stderr, b"background ready")
        expected = bytearray(320 * 240 * 3)

        # Cross both clipped edges, then write wholly inside each hidden margin.
        for x, y, width, height, color in [
            (314, 234, 6, 6, 32),
            (317, 0, 3, 5, 64),
            (0, 238, 8, 2, 96),
        ]:
            client.stdin.write(f"{x} {y} {width} {height} {color}\n".encode())
            client.stdin.flush()
            line(client.stderr, b"patch shown")

            for row in range(y, y + height):
                start = (row * 320 + x) * 3
                expected[start : start + width * 3] = bytes([color]) * (width * 3)

        # The client is blocked on stdin. Fullscreen exposes the saved margins
        # without another attach or damage request.
        s.send("Super+f")
        assert dump_frame(s.fd, s.path / "frame") == b"P6\n320 240\n255\n" + expected


def output_color():
    clipped_shm()

    for hdr in ("off", "on"):
        with session("--hdr", hdr, config="") as s:
            bg = s.process([HELPER, "0", "patch"], stdin=sp.PIPE, stderr=sp.PIPE)
            line(bg.stderr, b"background ready")

            def check_held():
                bg.stdin.write(b"check-held\n")
                bg.stdin.flush()
                line(bg.stderr, b"current held, previous released")

            if hdr == "off":
                check_held()
                bg.stdin.write(b"0 0 320 240 0\n")
                bg.stdin.flush()
                line(bg.stderr, b"patch shown")

            bg.stdin.write(b"17 21 3 2 255\n")
            bg.stdin.flush()
            line(bg.stderr, b"patch shown")

            def frame():
                return dump_frame(s.fd, s.path / "frame")

            if hdr == "off":
                check_held()
                pixels = bytearray(320 * 240 * 3)

                for y in (21, 22):
                    at = (320 * y + 17) * 3
                    pixels[at : at + 9] = bytes([255]) * 9

                assert frame() == b"P6\n320 240\n255\n" + pixels
                # Change released shm without damage, then cover and expose it.
                fd = next(
                    p
                    for p in Path(f"/proc/{bg.pid}/fd").iterdir()
                    if f"/shm-{bg.pid} " in os.readlink(p)
                )

                with open(fd, "r+b", buffering=0) as backing:
                    cover = s.client(80, "fixed")
                    s.pixels((160, 120, 80))
                    backing.write(bytes([127]) * (320 * 240 * 4))
                    cover.kill()
                    cover.wait()
                    assert frame() == b"P6\n320 240\n255\n" + pixels

                # Re-enter the direct path, truncate, then import a row past EOF.
                bg.stdin.write(b"0 0 320 240 0\n")
                bg.stdin.flush()
                line(bg.stderr, b"patch shown")

                with open(fd, "r+b", buffering=0) as backing:
                    backing.truncate(0)

                bg.stdin.write(b"recommit\n")
                bg.stdin.flush()
                line(bg.stderr, b"unreadable shm buffer")
                assert bg.wait() != 0
                events = s.finish()
                paths = [
                    row[1] for row in events if row[0] == "present" and row[1].startswith("path=")
                ]
                assert ["path=direct", "path=compose", "path=direct"] == paths[1:4], paths
                assert all(row[0] != "output-color" for row in events)
                continue

            def check(white):
                header, data = frame().split(b"\n1023\n", 1)
                assert header == b"P6\n320 240" and len(data) == 320 * 240 * 6

                for x, y, expected in ((17, 21, white), (19, 22, white), (20, 21, 0)):
                    rgb = struct.unpack_from(">3H", data, (320 * y + x) * 6)
                    assert all(abs(n - expected) <= (1 if expected else 0) for n in rgb), rgb

            check(594)
            (s.path / "config/wm/config").write_text("output {\n reference-white = 100\n}\n")
            line(s.wm.stderr, b"^config ok$")
            check(520)
            events = s.finish()
            changes = [r[1:] for r in events if r[0] == "output-color"]
            assert changes == [["hdr=on", "tf=pq", f"white={n}"] for n in (203, 100)]
            counts = [int(r[1]) for r in events if r[0] == "output-color-pixels"]
            assert counts[-2:] == [6, 320 * 240], counts


def hdr_blur():
    config = "app tool {\n floating = yes\n opacity = 0%\n blur = 12\n}\n"

    for mode in ("uniform", "uniform-argb"):
        with session("--hdr", "off", config=config) as s:
            lower = s.process([HELPER, f"color-patch-{mode}"], stdin=sp.PIPE, stderr=sp.PIPE)
            line(lower.stderr, b"patch shown")
            at = lambda y: (320 * y + 160) * 3
            source = s.pixels()
            white = source[at(100) : at(100) + 3]
            assert min(white) > 100 and source[at(140) : at(140) + 3] == bytes(3)
            s.client(80, "float", "tool")
            blurred = s.pixels((160, 100, white), (160, 140, 0))
            edge = blurred[at(120) : at(120) + 3]
            assert all(0 < c < limit for c, limit in zip(edge, white)), edge

            if mode == "uniform":
                expected = blurred
            else:
                assert blurred == expected

            assert any(row[0] == "blur-tiles" for row in s.finish())


def hdr_surfaces():
    for hdr, mode in (("on", "copy"), ("on", "direct"), ("off", "alpha"), ("on", "alpha")):
        peak = 600 if mode == "direct" else 1000
        config = f"output {{\n peak = {peak}\n}}\n"

        with session("--hdr", hdr, "--render-threads", "1", config=config) as s:
            client = s.process([HELPER, f"color-patch-{mode}"], stdin=sp.PIPE, stderr=sp.PIPE)
            line(client.stderr, b"patch shown")

            if mode == "copy":
                data = dump_frame(s.fd, s.path / "frame").split(b"\n1023\n", 1)[1]
                assert all(
                    abs(n - 594) <= 1 for n in struct.unpack_from(">3H", data, (320 * 10 + 10) * 6)
                )
                s.send("Super+f")
                serial = dump_frame(s.fd, s.path / "frame")
                data = serial.split(b"\n1023\n", 1)[1]
                row = b"".join(
                    struct.pack(">3H", *((594, 594, 594) if x < 160 else (x, 769, 57)))
                    for x in range(320)
                )
                assert data == row * 240
            elif hdr == "on" and mode == "alpha":
                serial = dump_frame(s.fd, s.path / "frame")
                data = serial.split(b"\n1023\n", 1)[1]

                def rgb(x):
                    return struct.unpack_from(">3H", data, (320 * 10 + x) * 6)

                assert rgb(10) == (594, 594, 594), rgb(10)

                # One-third reference white over two-thirds of the desktop background.
                for bg, mixed in zip(rgb(60), rgb(100)):

                    def decode(c):
                        v = (c / 1023) ** (32 / 2523)
                        return 10000 * (
                            max(v - 3424 / 4096, 0) / (2413 / 128 - 2392 / 128 * v)
                        ) ** (16384 / 2610)

                    assert abs(decode(mixed) - (decode(594) + 2 * decode(bg)) / 3) < 1, (bg, mixed)
            elif hdr == "on":
                serial = dump_frame(s.fd, s.path / "frame")
                data = serial.split(b"\n1023\n", 1)[1]
                white = struct.unpack_from(">3H", data, (320 * 10 + 10) * 6)
                highlight = struct.unpack_from(">3H", data, (320 * 10 + 220) * 6)
                assert all(0 < n <= 595 for n in white), white
                assert all(595 < n < 712 for n in highlight), highlight
                s.client(80, "fixed")
                data = dump_frame(s.fd, s.path / "frame").split(b"\n1023\n", 1)[1]
                assert struct.unpack_from(">H", data, (120 * 320 + 160) * 6)[0] < 594
            else:
                data = dump_frame(s.fd, s.path / "frame").split(b"\n255\n", 1)[1]
                at = (320 * 10 + 60) * 3
                assert data[at : at + 3] == bytes((21, 24, 30))
                white, highlight = (data[(320 * 10 + x) * 3] for x in (10, 220))
                assert 0 < white < highlight <= 255, (white, highlight)

            paths = [r[2] for r in s.finish() if r[0] == "hdr-surface"]
            assert paths == (
                ["path=direct", "path=copy"]
                if mode == "copy"
                else ["path=over"]
                if hdr == "on" and mode == "alpha"
                else ["path=direct", "path=fallback"]
                if hdr == "on"
                else ["path=fallback"]
            ), paths

        if hdr == "on":
            with session("--hdr", hdr, "--render-threads", "8", config=config) as s:
                client = s.process([HELPER, f"color-patch-{mode}"], stdin=sp.PIPE, stderr=sp.PIPE)
                line(client.stderr, b"patch shown")

                if mode == "copy":
                    s.send("Super+f")

                assert serial == dump_frame(s.fd, s.path / "frame"), mode
                s.finish()


def pixel_pool():
    dumps = []

    for threads in ("1", "4"):
        with session("--hdr", "on", "--render-threads", threads) as s:
            bg = s.process([HELPER, "0", "patch"], stdin=sp.PIPE, stderr=sp.PIPE)
            line(bg.stderr, b"background ready")
            bg.stdin.write(b"9 7 297 221 143\n")
            bg.stdin.flush()
            line(bg.stderr, b"patch shown")
            dumps.append(dump_frame(s.fd, s.path / "frame"))
            s.finish()

    assert dumps[0] == dumps[1]


def pixel_panic():
    with session("--hdr", "on", "--render-threads", "4", env={"WM_TEST_PIXEL_PANIC": "1"}) as s:
        bg = s.process([HELPER, "0", "patch"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(bg.stderr, b"background ready")
        bg.stdin.write(b"9 7 297 221 143\n")
        bg.stdin.flush()
        assert s.wm.wait() == 101
        err = s.wm.stderr.read()
        assert b"wm-pixel-" in err and b"test pixel worker panic" in err
