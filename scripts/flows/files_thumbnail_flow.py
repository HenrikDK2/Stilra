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


def files_legacy_thumbnails():
    config = CONFIG + "files {\n    view = grid\n}\n"
    gif = bytes.fromhex("47494638376101000100800000ff00000000002c00000000010001000002024401003b")
    bmp = (
        b"BM"
        + struct.pack("<III", 58, 0, 54)
        + struct.pack("<IiiHH6I", 40, 1, 1, 1, 24, 0, 0, 0, 0, 0, 0)
        + b"\0\xff\0\0"
    )
    png = rgb_png((0, 0, 255))
    ico = struct.pack("<3H4B2H2I", 0, 1, 1, 2, 1, 0, 0, 1, 24, len(png), 22) + png

    with TemporaryDirectory(prefix="files-legacy-thumbnails-") as directory:
        source = Path(directory) / "photos"
        source.mkdir()
        (source / "a.GIF").write_bytes(gif)
        (source / "b.bmp").write_bytes(bmp)
        (source / "c.ico").write_bytes(ico)

        with files_session(
            size="800x480",
            config=config,
            start_path=source,
            app_env={"XDG_CACHE_HOME": str(Path(directory) / "cache")},
        ) as (display, app, _, _):
            _, samples = thumbnail_fill(app)
            assert [hit for hit, _ in samples] == [False] * 3, samples
            frame = display.frame()
            assert frame.pixel(360, 110) == (255, 0, 0)
            assert frame.pixel(520, 110) == (0, 255, 0)
            assert frame.pixel(680, 110) == (0, 0, 255)


def rgb_tiff(rgb):
    """1x1 little-endian baseline TIFF, uncompressed RGB."""
    entries = [
        (256, 3, 1, 1),  # width
        (257, 3, 1, 1),  # height
        (258, 3, 3, 128),  # bits per sample, stored after the directory
        (259, 3, 1, 1),  # no compression
        (262, 3, 1, 2),  # RGB
        (273, 4, 1, 8),  # strip offset
        (277, 3, 1, 3),  # samples per pixel
        (278, 3, 1, 1),  # rows per strip
        (279, 4, 1, 3),  # strip byte count
    ]
    directory = struct.pack("<H", len(entries))

    for tag, kind, count, value in entries:
        directory += struct.pack("<HHII", tag, kind, count, value)

    return (
        b"II*\0"
        + struct.pack("<I", 14)
        + bytes(rgb)
        + b"\0\0\0"
        + directory
        + b"\0\0\0\0"
        + struct.pack("<3H", 8, 8, 8)
    )


def solid_svg(color):
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8">'
        f'<rect width="8" height="8" fill="{color}"/></svg>'
    ).encode()


def files_tiff_svg_thumbnails():
    config = CONFIG + "files {\n    view = grid\n}\n"

    with TemporaryDirectory(prefix="files-tiff-svg-thumbnails-") as directory:
        source = Path(directory) / "photos"
        source.mkdir()
        (source / "a.tiff").write_bytes(rgb_tiff((0, 0, 255)))
        (source / "b.SVG").write_bytes(solid_svg("#ffff00"))

        with files_session(
            size="800x480",
            config=config,
            start_path=source,
            app_env={"XDG_CACHE_HOME": str(Path(directory) / "cache")},
        ) as (display, app, _, _):
            _, samples = thumbnail_fill(app)
            assert [hit for hit, _ in samples] == [False] * 2, samples
            frame = display.frame()
            assert frame.pixel(360, 110) == (0, 0, 255)
            assert frame.pixel(520, 110) == (255, 255, 0)
