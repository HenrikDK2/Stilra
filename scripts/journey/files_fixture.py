"""Image and archive inputs for the Files journey."""

import struct
import zipfile
import zlib


def fixture_png():
    def chunk(tag, data):
        body = tag + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", 24, 24, 8, 2, 0, 0, 0)
    scanline = b"\x00" + bytes((235, 21, 161)) * 24

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(scanline * 24))
        + chunk(b"IEND", b"")
    )


def corrupt_archive(path):
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("payload.txt", b"archive payload")

    path.write_bytes(path.read_bytes().replace(b"archive payload", b"damaged payload"))
