"""Verify headless SDR and PQ output using a damaged client patch."""
import struct
import subprocess as sp

from flow_session import HELPER, line, session
from session_io import dump_frame


def output_color():
    for hdr in ("off", "on"):
        with session("--hdr", hdr, config="") as s:
            bg = s.process([HELPER, "0", "patch"], stdin=sp.PIPE, stderr=sp.PIPE)
            line(bg.stderr, b"background ready")
            bg.stdin.write(b"17 21 3 2 255\n")
            bg.stdin.flush()
            line(bg.stderr, b"patch shown")

            def frame():
                return dump_frame(s.fd, s.path / "frame")

            if hdr == "off":
                pixels = bytearray(320 * 240 * 3)
                for y in (21, 22):
                    at = (320 * y + 17) * 3
                    pixels[at:at+9] = bytes([255]) * 9
                assert frame() == b"P6\n320 240\n255\n" + pixels
                assert all(row[0] != "output-color" for row in s.finish())
                continue

            def check(white):
                header, data = frame().split(b"\n1023\n", 1)
                assert header == b"P6\n320 240" and len(data) == 320*240*6
                for x, y, expected in ((17, 21, white), (19, 22, white), (20, 21, 0)):
                    rgb = struct.unpack_from(">3H", data, (320*y+x)*6)
                    assert all(abs(n-expected) <= (1 if expected else 0) for n in rgb), rgb

            check(594)
            (s.path / "config/wm/config").write_text("output {\n reference-white = 100\n}\n")
            line(s.wm.stderr, b"^config ok$")
            check(520)
            events = s.finish()
            changes = [r[1:] for r in events if r[0] == "output-color"]
            assert changes == [["hdr=on", "tf=pq", f"white={n}"] for n in (203, 100)]
            counts = [int(r[1]) for r in events if r[0] == "output-color-pixels"]
            assert counts[-2:] == [6, 320*240], counts
