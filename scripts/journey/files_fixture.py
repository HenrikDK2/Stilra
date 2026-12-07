"""Test inputs and desktop entries for the Files journey."""

import os
import shlex
import struct
import subprocess
import tempfile
import zipfile
from contextlib import contextmanager
from pathlib import Path

from directory_events import CREATE, DirectoryEvents
from frame_pixels import rgb_png

APPIMAGE_RGB = (17, 211, 87)
EXECUTABLE_RGB = (231, 103, 27)
FOLDER_RGB = (87, 155, 237)
PROPERTIES_RGB = (86, 116, 138)
DISABLED_RGB = (51, 69, 82)


def fixture_theme(focus):
    return (
        "theme {\n popover = #493366\n accent = #1266aa\n accent-soft = #2b527d\n"
        f" separator = #715a8b\n card = #315677\n focus = #{focus.hex()}\n"
        f" toggle-off = #{bytes(DISABLED_RGB).hex()}\n}}\n"
    )


def save_preview(desktop, frame, name, rect):
    artifacts = Path("/workspace/.target")

    if artifacts.is_dir():
        renderer = desktop.env["STILRA_HEADLESS_RENDERER"]
        (artifacts / f"files-{name}-{renderer}.ppm").write_bytes(frame.crop(*rect).ppm())


def fixture_png(color=(235, 21, 161), *, pixels=None):
    rows = (bytes(color) * 24 for _ in range(24)) if pixels is None else pixels
    return rgb_png(24, 24, rows)


@contextmanager
def companion_conflict(folder, target):
    source = folder / "second.png"
    destination = target / source.name
    source.write_bytes(b"Incoming")
    destination.write_bytes(b"Existing")

    try:
        yield
        assert destination.read_bytes() == b"Existing"
    finally:
        source.unlink()
        destination.unlink()


def fixture_archiver(home):
    script = home / ".archiver"
    gate = home / ".hold-archive"
    ready = gate.with_suffix(".open")
    script.write_text(
        "#!/bin/sh\n"
        f'if [ "$1" = -a ] && [ -p {shlex.quote(str(gate))} ]; then\n'
        f"    exec 3< {shlex.quote(str(gate))}\n"
        f"    : > {shlex.quote(str(ready))}\n"
        "    read -r go <&3\n"
        "    exec 3<&-\n"
        "fi\n"
        'exec bsdtar "$@"\n'
    )
    script.chmod(0o700)

    return script, gate


@contextmanager
def hold_archive(gate):
    os.mkfifo(gate, 0o600)
    ready = gate.with_suffix(".open")

    with (
        DirectoryEvents(gate.parent, CREATE) as events,
        os.fdopen(os.open(gate, os.O_RDWR), "wb") as stream,
    ):
        try:
            yield lambda: next(name for name in events.names() if name == os.fsencode(ready.name))
        finally:
            stream.write(b"go\n")
            stream.flush()
            gate.unlink()
            ready.unlink(missing_ok=True)


def fixture_properties(home):
    root = home / "00-Copies"
    entries = root / "entries"
    entries.mkdir(parents=True)
    (entries / "nested").mkdir()
    (entries / "alpha.bin").write_bytes(b"a" * 1536)
    (entries / "nested/beta.bin").write_bytes(b"b" * 2560)
    image = root / "sample.png"
    image.write_bytes(fixture_png(PROPERTIES_RGB))
    image.chmod(0o600)

    return root, image


def fixture_properties_desktop_entry(desktop):
    apps = Path(desktop.env["XDG_DATA_HOME"]) / "applications"
    apps.mkdir(parents=True, exist_ok=True)
    (apps / "journey-properties.desktop").write_text(
        "[Desktop Entry]\nType=Application\nName=000 Journey Properties\n"
        "Exec=true %f\nMimeType=image/png;\n"
    )
    mime = apps.parent / "mime"
    (mime / "image").mkdir(parents=True, exist_ok=True)
    (mime / "globs2").write_text("50:image/png:*.png\n")
    (mime / "image/png.xml").write_text("<mime-type><comment>PNG image</comment></mime-type>\n")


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


def assert_compact_frost(frame, tint):
    # The test theme uses a purple glass tint, distinct from Files' list colors.
    # Measure its widest horizontal run above the body and buttons.
    widest = (0, 0, 0)

    for y in range(440, 575):
        start = None

        for x in range(730, 1520):
            red, green, blue = frame.pixel(x, y)
            glass = 45 < red < 130 and blue - red > 21 and blue - green > 34

            if glass:
                if start is None:
                    start = x
            elif start is not None:
                widest = max(widest, (x - start, start, y))
                start = None

        if start is not None:
            widest = max(widest, (1520 - start, start, y))

    width, start, y = widest
    assert 486 <= width <= 500, f"Expected a 432px card at 1.15, saw a {width}px glass run"
    backdrop = frame.pixel(start - 24, y)
    mixed = tuple((217 * tint + 38 * under + 127) // 255 for tint, under in zip(tint, backdrop))
    pixels = [frame.pixel(x, y) for x in range(start + 16, start + width - 16)]
    glass_pixels = sum(
        max(abs(channel - expected) for channel, expected in zip(pixel, mixed)) <= 2
        for pixel in pixels
    )
    assert glass_pixels >= len(pixels) * 0.95, f"Card lacks Frost pixels near {mixed}"

    return start + width
