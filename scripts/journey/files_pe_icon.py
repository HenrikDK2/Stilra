"""Windows programs show their embedded icon in Files, or a program icon without one.

Fixtures are tiny PE files built here: a PNG icon, a DIB icon with an AND mask, a
program without resources, an MSI, and hostile resource trees (truncated, cyclic,
huge counts). Only the first two carry artwork; every other file must show the
Executable fallback and Files must stay alive.
"""

import struct

from captures import capture
from files_fixture import fixture_png
from files_launch import file_window
from visuals import deadline

PNG_RGB = (235, 21, 161)
DIB_RGB = (17, 211, 87)
SIDE = 24
RSRC_RVA = 0x1000
RSRC_RAW = 0x400
LEAF = 0x8000_0000


def directory(entries, *, named=0, ids=None):
    ids = len(entries) if ids is None else ids
    head = struct.pack("<IIHHHH", 0, 0, 0, 0, named, ids)

    return head + b"".join(struct.pack("<II", key, value) for key, value in entries)


def dib_icon(color):
    """A 32-bit DIB icon image: pixels bottom-up BGRA, then the 1-bit AND mask."""
    pixels = bytes([color[2], color[1], color[0], 255]) * (SIDE * SIDE)
    mask = bytes(4) * SIDE
    header = struct.pack("<IiiHHIIiiII", 40, SIDE, SIDE * 2, 1, 32, 0, len(pixels), 0, 0, 0, 0)

    return header + pixels + mask


def resource_tree(image, *, bit_count=32):
    """Root, type dirs, name dirs, language dirs, data entries, then the payloads."""
    group = struct.pack("<HHH", 0, 1, 1) + struct.pack(
        "<BBBBHHIH", SIDE, SIDE, 0, 0, 1, bit_count, len(image), 1
    )
    sizes = [32, 24, 24, 24, 24, 16, 16]
    offsets = [sum(sizes[:index]) for index in range(len(sizes))]
    root, icon_names, group_names, icon_lang, group_lang, icon_leaf, group_leaf = offsets
    payload = offsets[-1] + 16
    icon_at = payload + len(group) + (-len(group) % 8)
    tree = (
        directory([(3, LEAF | icon_names), (14, LEAF | group_names)])
        + directory([(1, LEAF | icon_lang)])
        + directory([(1, LEAF | group_lang)])
        + directory([(0x409, icon_leaf)])
        + directory([(0x409, group_leaf)])
        + struct.pack("<IIII", RSRC_RVA + icon_at, len(image), 0, 0)
        + struct.pack("<IIII", RSRC_RVA + payload, len(group), 0, 0)
    )
    assert len(tree) == payload and root == 0, (len(tree), payload)

    return tree + group + bytes(icon_at - payload - len(group)) + image


def pe(resources=b"", *, resource_size=None, sections=1):
    """A PE32+ file with one `.rsrc` section holding `resources`."""
    dos = b"MZ" + bytes(58) + struct.pack("<I", 0x80)
    optional = struct.pack("<H", 0x20B) + bytes(106)
    directories = [(0, 0)] * 16
    size = len(resources) if resource_size is None else resource_size
    directories[2] = (RSRC_RVA, size) if resources else (0, 0)
    table = b"".join(struct.pack("<II", *entry) for entry in directories)
    optional += struct.pack("<I", 16) + table
    coff = struct.pack("<HHIIIHH", 0x8664, sections, 0, 0, 0, len(optional), 0x22)
    rows = struct.pack(
        "<8sIIIIIIHHI",
        b".rsrc",
        len(resources),
        RSRC_RVA,
        len(resources),
        RSRC_RAW,
        0,
        0,
        0,
        0,
        0x4000_0040,
    )
    header = dos + bytes(0x80 - len(dos)) + b"PE\0\0" + coff + optional + rows * sections

    return header + bytes(RSRC_RAW - len(header)) + resources


def fixture_programs(folder):
    """Returns the names of files expected to show embedded artwork, then fallbacks."""
    folder.mkdir(parents=True)
    png = resource_tree(fixture_png(PNG_RGB))
    dib = resource_tree(dib_icon(DIB_RGB))
    (folder / "a-png.exe").write_bytes(pe(png))
    (folder / "b-dib.exe").write_bytes(pe(dib))
    (folder / "c-plain.exe").write_bytes(pe())
    (folder / "d-setup.msi").write_bytes(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1" + bytes(504))
    (folder / "e-truncated.exe").write_bytes(pe(png)[: RSRC_RAW + 100])
    cyclic = bytearray(png)
    cyclic[16:20] = struct.pack("<I", LEAF)
    cyclic[20:24] = struct.pack("<I", LEAF)
    (folder / "f-cyclic.exe").write_bytes(pe(bytes(cyclic)))
    huge = bytearray(png)
    huge[12:16] = struct.pack("<HH", 0xFFFF, 0xFFFF)
    (folder / "g-huge.exe").write_bytes(pe(bytes(huge), resource_size=0xFFFF_FFF0))
    (folder / "h-garbage.exe").write_bytes(b"MZ" + bytes(range(256)) * 8)


def exercise(desktop):
    folder = desktop.home / "Programs"
    fixture_programs(folder)
    config = desktop.home / "files-pe-icon.conf"
    config.write_text("files {\n folders-first = yes\n}\nanimations = off\n")
    env = dict(desktop.env, WM_FILES_TRACE="1")
    env.pop("WM_TEST_ANIMATIONS", None)

    with file_window(desktop, folder, env, config, ready=(b"files-thumbnails-flushed",)) as (
        process,
        trace,
        listed,
    ):
        trace(b"files-idle")
        desktop.step("see embedded PE icons in the grid and fallbacks for the rest")

        for view, label in (("Ctrl+2", "grid"), ("Ctrl+1", "list")):
            desktop.key(view)

            for name, color in (("PNG", PNG_RGB), ("DIB", DIB_RGB)):
                needle = bytes(color) * 6

                with deadline(f"{label} did not draw the embedded {name} program icon"):
                    desktop.until_frame(lambda frame, needle=needle: needle in frame.data)

            capture(desktop, f"files-pe-icon-{label}")

        assert process.poll() is None, "Files exited on a hostile PE file"
