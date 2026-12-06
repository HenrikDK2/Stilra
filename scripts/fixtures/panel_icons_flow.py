"""Panel dock icons from a fixture icon theme tree in a private headless session."""

import struct
import zlib


SIZE = "320x1000"
WIDTH = 320
PNG_FLAG = 4
RED, GREEN, BLUE, YELLOW, CYAN = "ff0000", "00ff00", "0000ff", "ffff00", "00ffff"
# Dock order: icon-less app first, so the last queued load always changes pixels.
DOCK = ("cache-trap", "missing-app", "svg-app", "inherited-app", "desktop-app", "wmclass-app")
# Widget centers: rail margin 8, tile 44 px at 87 + 52 per entry (two switcher pills above).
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


def gtk_hash(name):
    """GTK's icon name hash: h = h * 31 + c over the characters."""
    value = ord(name[0])

    for character in name[1:]:
        value = (value * 31 + ord(character)) & 0xFFFFFFFF

    return value


def icon_cache(directories, icons, buckets=3):
    """GTK `icon-theme.cache` bytes; `icons` maps a name to its (directory index, flags)."""
    names = sorted(icons)
    table = 12
    chains = table + 4 + 4 * buckets
    images = chains + 12 * len(names)
    strings = images + sum(4 + 8 * len(icons[name]) for name in names)
    directory_table = strings + sum(len(name) + 1 for name in names)
    directory_strings = directory_table + 4 + 4 * len(directories)

    image_offsets = {}
    name_offsets = {}
    cursor = images

    for name in names:
        image_offsets[name] = cursor
        cursor += 4 + 8 * len(icons[name])

    cursor = strings

    for name in names:
        name_offsets[name] = cursor
        cursor += len(name) + 1

    heads = [0xFFFFFFFF] * buckets
    chain_entries = b""

    for index, name in enumerate(names):
        bucket = gtk_hash(name) % buckets
        chain_entries += struct.pack(">III", heads[bucket], name_offsets[name], image_offsets[name])
        heads[bucket] = chains + 12 * index

    image_lists = b"".join(
        struct.pack(">I", len(icons[name]))
        + b"".join(struct.pack(">HHI", index, flags, 0) for index, flags in icons[name])
        for name in names
    )
    offsets = []
    cursor = directory_strings

    for directory in directories:
        offsets.append(cursor)
        cursor += len(directory) + 1

    return (
        struct.pack(">HHII", 1, 0, table, directory_table)
        + struct.pack(">I", buckets)
        + b"".join(struct.pack(">I", head) for head in heads)
        + chain_entries
        + image_lists
        + b"".join(name.encode() + b"\0" for name in names)
        + struct.pack(">I", len(directories))
        + b"".join(struct.pack(">I", offset) for offset in offsets)
        + b"".join(directory.encode() + b"\0" for directory in directories)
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
    """Papirus-Dark (svg) -> Parent (png, cached) -> hicolor (png, wrong size); Plain overrides."""
    dark = theme(root, "Papirus-Dark", {"scalable/apps": ("Scalable", 48)}, "Parent")
    (dark / "scalable/apps/svg-app.svg").write_text(svg(RED))
    parent = theme(root, "Parent", {"32x32/apps": ("Fixed", 32)})
    (parent / "32x32/apps/inherited-app.png").write_bytes(png(BLUE, 32))
    # The cache is authoritative, as in GTK: this file is not listed, so it is never probed.
    (parent / "32x32/apps/cache-trap.png").write_bytes(png(BLUE, 32))
    (parent / "icon-theme.cache").write_bytes(
        icon_cache(["32x32/apps"], {"inherited-app": [(0, PNG_FLAG)]})
    )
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

    # Bookmarks must be installed apps; these have no `Icon=`, so the app ID names the icon.
    for app in ("cache-trap", "missing-app", "svg-app", "inherited-app"):
        (applications / f"{app}.desktop").write_text(
            f"[Desktop Entry]\nName={app}\nExec={app}\nType=Application\n"
        )

    # File name does not match the app ID; StartupWMClass does.
    (applications / "org.example.Unrelated.desktop").write_text(
        "[Desktop Entry]\nName=Class\nIcon=class-icon\n"
        "StartupWMClass=wmclass-app\nType=Application\n"
    )


def center(index):
    return 8 + 87 + 52 * index + 22
