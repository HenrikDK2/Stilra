"""Exercise thumbnail paint, invalidation and persistent cache in headless files."""

import struct
import zlib
from pathlib import Path
from tempfile import TemporaryDirectory

from files_app_flow import CONFIG, files_session
from flow_session import line

JPEG = Path(__file__).resolve().parents[2] / "libs/toolkit/image/tests/images/2x2-baseline.jpg"
WEBP = JPEG.with_name("webp-green.webp")


def rgb_png(rgb):
    def chunk(tag, body):
        return struct.pack(">I", len(body)) + tag + body + struct.pack(">I", zlib.crc32(tag + body))

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">2I5B", 2, 1, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(b"\0" + bytes(rgb) * 2))
        + chunk(b"IEND", b"")
    )


def thumbnail_fill(app):
    samples = []

    while True:
        message = line(app.stderr, rb"files-(thumbnail hit=|thumbnails-filled)")
        elapsed = int(message.split(b"ns=")[1])

        if b"filled" in message:
            return elapsed, samples

        samples.append((b"hit=1" in message, elapsed))


def files_thumbnails():
    config = CONFIG + "files {\n    view = grid\n}\n"
    red = (255, 0, 0)
    green = (0, 255, 0)

    with TemporaryDirectory(prefix="files-thumbnails-") as directory:
        source = Path(directory) / "photos"
        source.mkdir()
        png = source / "a.png"
        png.write_bytes(rgb_png(red))
        (source / "b.jpeg").write_bytes(JPEG.read_bytes())
        (source / "c.webp").write_bytes(WEBP.read_bytes())
        (source / "d.ppm").write_bytes(b"P3 1 1 255 0 255 0")
        cache = Path(directory) / "cache"
        env = {"XDG_CACHE_HOME": str(cache)}

        with files_session(size="800x480", config=config, start_path=source, app_env=env) as (
            display,
            app,
            _,
            _,
        ):
            _, samples = thumbnail_fill(app)
            assert [hit for hit, _ in samples] == [False] * 4, samples
            frame = display.frame()
            assert frame.pixel(360, 110) == red
            assert frame.pixel(680, 110) == green

            replacement = png.with_suffix(".tmp")
            replacement.write_bytes(rgb_png(green))
            replacement.replace(png)
            _, samples = thumbnail_fill(app)
            assert [hit for hit, _ in samples] == [False], samples
            display.send("Ctrl+1")
            thumbnail_fill(app)
            assert display.frame().pixel(260, 100) == green

            display.send("Ctrl+2")
            _, samples = thumbnail_fill(app)
            assert [hit for hit, _ in samples] == [True] * 4, samples
            assert display.frame().pixel(360, 110) == green
            line(app.stderr, b"files-thumbnails-flushed")

        root = cache / "wm/files/thumbs"
        assert root.stat().st_mode & 0o777 == 0o700
        assert (root / "index").is_file()
