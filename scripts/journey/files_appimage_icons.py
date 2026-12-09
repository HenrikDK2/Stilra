"""Check embedded AppImage icons for every archive layout people download, in Grid and List."""

import struct
import subprocess
import tempfile
from pathlib import Path

from files_drag_trash import open_path
from files_feedback import discard_old_frames
from files_fixture import fixture_png
from visuals import deadline

# One solid color per layout; the Files grid and list must both draw it.
LAYOUTS = {
    "a-gzip": (201, 30, 30),
    "b-xz": (30, 201, 30),
    "c-zstd": (30, 30, 201),
    "d-root-icon-key": (201, 201, 30),
    "e-symlink-chain": (201, 30, 201),
    "f-absolute-link": (30, 201, 201),
    "g-pixmaps": (250, 60, 140),
    "h-dwarfs": (120, 20, 240),
    "i-many-files": (20, 240, 120),
    "j-lz4-no-diricon": (150, 150, 150),
}
DESKTOP = "[Desktop Entry]\nType=Application\nName=Game\nExec=game\nIcon=shadps4\n"


def tree(root, name, color):
    png = fixture_png(color)
    icons = root / "usr/share/icons/hicolor/256x256/apps"

    if name == "d-root-icon-key":
        (root / "game.desktop").write_text(DESKTOP)
        (root / "shadps4.png").write_bytes(png)
    elif name == "e-symlink-chain":
        icons.mkdir(parents=True)
        (icons / "game.png").write_bytes(png)
        (root / "hop2").symlink_to("usr/share/icons/hicolor/256x256/apps/game.png")
        (root / "hop1").symlink_to("hop2")
        (root / ".DirIcon").symlink_to("hop1")
    elif name == "f-absolute-link":
        icons.mkdir(parents=True)
        (icons / "game.png").write_bytes(png)
        (root / ".DirIcon").symlink_to("/usr/share/icons/hicolor/256x256/apps/game.png")
    elif name in ("g-pixmaps", "j-lz4-no-diricon"):
        (root / "usr/share/pixmaps").mkdir(parents=True)
        (root / "usr/share/pixmaps/game.png").write_bytes(png)
    elif name == "i-many-files":
        icons.mkdir(parents=True)
        (icons / "game.png").write_bytes(png)
        docs = root / "usr/share/doc"
        docs.mkdir(parents=True)

        for index in range(40000):
            (docs / f"a-rather-long-documentation-file-name-{index:06}.txt").write_bytes(b"")
    else:
        (root / "logo.png").write_bytes(png)
        (root / ".DirIcon").symlink_to("logo.png")


def runtime_header():
    # A non-runnable ELF64 header followed by one null section entry, as the other fixtures use.
    ident = b"\x7fELF\x02\x01\x01\x00AI\x02" + bytes(5)

    fields = (ident, 2, 62, 1, 0, 0, 64, 0, 64, 0, 0, 64, 1, 0)

    return struct.pack("<16sHHIQQQIHHHHHH", *fields) + bytes(64)


def build(folder, name, color, scratch):
    root = Path(scratch) / name
    root.mkdir()
    tree(root, name, color)
    image = folder / f"{name}.AppImage"
    header = runtime_header()
    compression = {"a-gzip": "gzip", "b-xz": "xz", "c-zstd": "zstd", "j-lz4-no-diricon": "lz4"}

    if name == "h-dwarfs":
        stub = Path(scratch) / "stub"
        stub.write_bytes(header)
        subprocess.run(
            ["mkdwarfs", "-i", str(root), "-o", str(image), "--header", str(stub), "-l", "1"],
            check=True,
            capture_output=True,
        )
    else:
        comp = compression.get(name, "gzip")
        offset = str(len(header))
        quiet = ["-processors", "1", "-quiet", "-no-progress"]
        subprocess.run(
            ["mksquashfs", str(root), str(image), "-offset", offset, "-noappend", *quiet]
            + ["-comp", comp],
            check=True,
        )

        with image.open("r+b") as output:
            output.write(header)

    # A download that was never made executable must still show its icon.
    image.chmod(0o644 if name == "c-zstd" else 0o755)


def fixture_icon_appimages(folder):
    folder.mkdir()

    with tempfile.TemporaryDirectory() as scratch:
        for name, color in LAYOUTS.items():
            build(folder, name, color, scratch)


def missing(frame, names):
    return [name for name in names if bytes(LAYOUTS[name]) * 12 not in frame.data]


def inspect_appimage_icons(desktop, listed):
    discard_old_frames(desktop)
    desktop.step("see the embedded icon of every AppImage layout in Grid and List")
    folder = desktop.home / ".appimage-icons"
    fixture_icon_appimages(folder)
    open_path(desktop, folder, listed)
    rect = (240, 90, 1680, 900)

    for view, keys in (("Grid", ("Ctrl+2", "Ctrl+0")), ("List", ("Ctrl+1",))):
        desktop.key(*keys)

        with deadline(f"{view} did not draw every AppImage icon at once"):
            shot = desktop.region(rect, lambda shot: not missing(shot, LAYOUTS))

        assert not missing(shot, LAYOUTS), (view, missing(shot, LAYOUTS))
