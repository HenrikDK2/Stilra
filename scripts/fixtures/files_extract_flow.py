"""Archive extraction through a private Files window."""

import os
import struct
import subprocess as sp
import sys
import zlib

from flow_session import line


def make_archive(tool, home, name, entries):
    source = home.parent / "archive-source"
    source.mkdir(exist_ok=True)

    if name.endswith(".rar"):
        make_stored_rar(home / name, source, entries)
        return

    sp.run([tool, "-a", "-cf", home / name, "-C", source, *entries], check=True)


def make_stored_rar(path, source, entries):
    """Write RAR4 headers for plain files without compression."""

    def header(kind, flags, body=b""):
        data = struct.pack("<BHH", kind, flags, 7 + len(body)) + body
        return struct.pack("<H", zlib.crc32(data) & 0xFFFF) + data

    with path.open("wb") as stream:
        stream.write(b"Rar!\x1a\x07\0")
        stream.write(header(0x73, 0, bytes(6)))

        for name in entries:
            data = (source / name).read_bytes()
            encoded = os.fsencode(name)
            metadata = struct.pack(
                "<IIBIIBBHI",
                len(data),
                len(data),
                3,
                zlib.crc32(data),
                0x58210000,
                20,
                0x30,
                len(encoded),
                0o100644,
            )
            stream.write(header(0x74, 0x8000, metadata + encoded))
            stream.write(data)

        stream.write(header(0x7B, 0x4000))


def extract_ready(app, state="ok"):
    seen = [line(app.stderr, rb"files-ready|files-archiver (ok|missing)") for _ in range(2)]
    assert any(event.startswith(b"files-ready") for event in seen)
    assert any(event.startswith(f"files-archiver {state}".encode()) for event in seen)


def write_program(path, body):
    path.write_text(f"#!{sys.executable}\n{body}")
    path.chmod(0o700)
