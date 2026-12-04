"""Panel dock icons from a fixture icon theme tree in a private headless session."""

import struct
import subprocess
import zlib
from pathlib import Path
from tempfile import TemporaryDirectory

from flow_session import BIN, line, session
from session_io import dump_frame

SIZE = "320x1000"
WIDTH = 320
RED, GREEN, BLUE, YELLOW, CYAN = "ff0000", "00ff00", "0000ff", "ffff00", "00ffff"
# Dock order: icon-less app first, so the last queued load always changes pixels.
DOCK = ("missing-app", "svg-app", "inherited-app", "desktop-app", "wmclass-app")
# Widget centers: rail margin 8, tile 44 px at 227 + 52 per entry.
CENTER_X = 8 + 14 + 22


def png(color, side):
    """Solid opaque RGB PNG."""
    row = b"\0" + bytes.fromhex(color) * side
    raw = zlib.compress(row * side)

    def chunk(kind, body):
        checksum = struct.pack(">I", zlib.crc32(kind + body))

        return struct.pack(">I", len(body)) + kind + body + checksum

    header = struct.pack(">IIBBBBB", side, side, 8, 2, 0, 0, 0)

    chunks = chunk(b"IHDR", header) + chunk(b"IDAT", raw) + chunk(b"IEND", b"")

    return b"\x89PNG\r\n\x1a\n" + chunks


def svg(color):
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48">'
        f'<rect width="48" height="48" style="fill:#{color}"/></svg>'
    )


def theme(root, name, directories, inherits=""):
    """Writes index.theme; `directories` maps path to (type, size)."""
    folder = root / "icons" / name
    folder.mkdir(parents=True)
    listing = ",".join(directories)
    sections = "".join(
        f"\n[{path}]\nSize={size}\nType={kind}\n"
        + ("MinSize=16\nMaxSize=512\n" if kind == "Scalable" else "")
        for path, (kind, size) in directories.items()
    )
    header = f"[Icon Theme]\nName={name}\nDirectories={listing}\n"
    parents = f"Inherits={inherits}\n" if inherits else ""
    (folder / "index.theme").write_text(header + parents + sections)

    for path in directories:
        (folder / path).mkdir(parents=True, exist_ok=True)

    return folder


def fixture(root):
    """Papirus-Dark (svg) -> Parent (png) -> hicolor (png, wrong size); Plain overrides."""
    dark = theme(root, "Papirus-Dark", {"scalable/apps": ("Scalable", 48)}, "Parent")
    (dark / "scalable/apps/svg-app.svg").write_text(svg(RED))
    parent = theme(root, "Parent", {"32x32/apps": ("Fixed", 32)})
    (parent / "32x32/apps/inherited-app.png").write_bytes(png(BLUE, 32))
    base = theme(root, "hicolor", {"48x48/apps": ("Fixed", 48)})
    (base / "48x48/apps/shared-icon.png").write_bytes(png(GREEN, 48))
    plain = theme(root, "Plain", {"32x32/apps": ("Fixed", 32)})
    (plain / "32x32/apps/svg-app.png").write_bytes(png(YELLOW, 32))
    (base / "48x48/apps/class-icon.png").write_bytes(png(CYAN, 48))
    applications = root / "applications"
    applications.mkdir()
    (applications / "desktop-app.desktop").write_text(
        "[Desktop Entry]\nName=Desktop\nName[de]=Anwendung\nIcon=shared-icon\nType=Application\n"
    )
    # File name does not match the app ID; StartupWMClass does.
    (applications / "org.example.Unrelated.desktop").write_text(
        "[Desktop Entry]\nName=Class\nIcon=class-icon\n"
        "StartupWMClass=wmclass-app\nType=Application\n"
    )


def config(theme_line, font):
    dock = " ".join(DOCK)

    return f"panel {{\n    font = {font}\n    mono = {font}\n    dock = {dock}\n{theme_line}}}\n"


def center(index):
    return 8 + 227 + 52 * index + 22


def sample(frame, index):
    pixels = frame.split(b"\n255\n", 1)[1]
    offset = 3 * (WIDTH * center(index) + CENTER_X)

    return pixels[offset : offset + 3].hex()


def wait_icons(current, panel, count):
    """Blocks until `count` icons are cached and their repaint reached the compositor."""
    line(panel.stderr, rb"icon-cache %d \d+" % count)
    line(panel.stderr, b"widget-redraw")
    line(panel.stderr, b"panel-frame-ready")

    return dump_frame(current.fd, current.path / "frame")


def panel_icons():
    font = Path(__file__).resolve().parents[1] / "crates/shared/font/tests/fixtures/NotoSans.ttf"
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": SIZE}

    with TemporaryDirectory() as directory, session("--size", SIZE, env=env) as current:
        share = Path(directory)
        fixture(share)
        path = current.path / "panel-config"
        path.write_text(config("", font))
        private = [
            f"HOME={share}/home",
            f"XDG_DATA_HOME={share}/data-home",
            f"XDG_DATA_DIRS={share}",
        ]
        panel = current.process(
            ["env", *private, BIN / "panel", "--config", path], stderr=subprocess.PIPE
        )

        frame = wait_icons(current, panel, len(DOCK))
        # Scalable svg in the selected theme.
        assert sample(frame, 1) == RED, sample(frame, 1)
        # Found through Inherits, exact size.
        assert sample(frame, 2) == BLUE, sample(frame, 2)
        # desktop file Icon=, found only in hicolor at another size.
        assert sample(frame, 3) == GREEN, sample(frame, 3)
        # Desktop file found through StartupWMClass, not its file name.
        assert sample(frame, 4) == CYAN, sample(frame, 4)
        # No icon anywhere: the generic glyph, not a theme color.
        assert sample(frame, 0) not in (RED, GREEN, BLUE, YELLOW, CYAN)

        # Config override switches theme and redraws without restarting the panel.
        path.write_text(config("    icon-theme = Plain\n", font))
        frame = wait_icons(current, panel, len(DOCK))
        assert sample(frame, 1) == YELLOW, sample(frame, 1)
        assert sample(frame, 2) not in (BLUE, RED), sample(frame, 2)
        assert sample(frame, 3) == GREEN, sample(frame, 3)

        panel.terminate()
        panel.communicate()
        current.finish()
