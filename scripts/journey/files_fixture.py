"""Image and archive inputs for the Files journey."""

import struct
import subprocess
import tempfile
import zipfile
import zlib
from pathlib import Path

APPIMAGE_RGB = (17, 211, 87)
EXECUTABLE_RGB = (231, 103, 27)
FOLDER_RGB = (87, 155, 237)


def fixture_png(color=(235, 21, 161), *, pixels=None):
    def chunk(tag, data):
        body = tag + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", 24, 24, 8, 2, 0, 0, 0)
    scanline = b"\x00" + bytes(color) * 24
    data = scanline * 24 if pixels is None else b"".join(b"\x00" + row for row in pixels)

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(data))
        + chunk(b"IEND", b"")
    )


def fixture_appimages(folder, *, executable=None, artwork=None):
    folder.mkdir()

    with tempfile.TemporaryDirectory() as scratch:
        root = Path(scratch) / "app"
        root.mkdir()
        (root / "logo.png").write_bytes(artwork or fixture_png(APPIMAGE_RGB))
        (root / ".DirIcon").symlink_to("logo.png")
        # A non-runnable ELF64 header followed by one null section entry.
        ident = b"\x7fELF\x02\x01\x01\x00AI\x02" + bytes(5)
        header = struct.pack("<16sHHIQQQIHHHHHH", ident, 2, 62, 1, 0, 0, 64, 0, 64, 0, 0, 64, 1, 0)
        offset = 128

        if executable is not None:
            runtime = bytearray(executable.read_bytes())
            assert runtime[:6] == b"\x7fELF\x02\x01"
            sections = struct.unpack_from("<Q", runtime, 40)[0]
            entry_size, count = struct.unpack_from("<HH", runtime, 58)
            offset = sections + entry_size * count
            assert offset == len(runtime), (offset, len(runtime))
            runtime[8:11] = b"AI\x02"
            header = runtime

        image = folder / "Embedded.AppImage"
        subprocess.run(
            [
                "mksquashfs",
                str(root),
                str(image),
                "-offset",
                str(offset),
                "-noappend",
                "-processors",
                "1",
                "-quiet",
                "-no-progress",
            ],
            check=True,
        )

        with image.open("r+b") as output:
            output.write(header)

        if executable is None:
            (folder / "Malformed.AppImage").write_bytes(header + bytes(64))

    return image


def executable_appimage(root, executable, artwork):
    """Append an AppImage icon filesystem to a real executable."""
    embedded = fixture_appimages(root / "embedded", artwork=artwork)
    header = bytearray(executable.read_bytes())
    assert header[:6] == b"\x7fELF\x02\x01"
    sections = struct.unpack_from("<Q", header, 40)[0]
    entry_size, count = struct.unpack_from("<HH", header, 58)
    section_end = sections + entry_size * count
    header[8:11] = b"AI\x02"
    folder = root / "appimage"
    folder.mkdir()
    image = folder / "Terminal.AppImage"
    image.write_bytes(header[:section_end] + embedded.read_bytes()[128:])
    image.chmod(0o700)

    return image


def fixture_icon_theme(theme):
    places = theme / "48x48/places"
    mimetypes = theme / "48x48/mimetypes"
    places.mkdir(parents=True)
    mimetypes.mkdir()
    (theme / "index.theme").write_text(
        "[Icon Theme]\nName=Journey\nDirectories=48x48/places,48x48/mimetypes\n\n"
        "[48x48/places]\nSize=48\nType=Fixed\nContext=Places\n"
        "\n[48x48/mimetypes]\nSize=48\nType=Fixed\nContext=MimeTypes\n"
    )
    (places / "user-home.svg").write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48">'
        '<path fill="#ec15a1" d="M0 22 24 0 48 22V48H0Z"/></svg>'
    )
    (places / "folder.svg").write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48">'
        '<path fill="#579bed" d="M1 7H20L25 13H47V42H1Z"/></svg>'
    )
    (mimetypes / "application-x-executable.png").write_bytes(fixture_png(EXECUTABLE_RGB))


def corrupt_archive(path):
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("payload.txt", b"archive payload")

    path.write_bytes(path.read_bytes().replace(b"archive payload", b"damaged payload"))
