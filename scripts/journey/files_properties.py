"""Verify the Files selection's properties through the existing desktop flow."""

import configparser
import hashlib
import shutil
import time
from pathlib import Path

from files_fixture import fixture_png
from files_drag_trash import click
from visuals import FIELD_FOCUS as FOCUS, deadline, field_caret, first_map


PREVIEW = (86, 116, 138)
SELECTION = bytes.fromhex("382d1d")
ACCENT = bytes.fromhex("f5a524")
BACKGROUND = bytes.fromhex("14161c")
CARD = bytes.fromhex("212328")
INTER_SUBLABEL = "bae81ddc438bccfe00f914a1a2c17d65e2a486481b92538d782f08d42579402f"


def properties_origin(frame):
    line = BACKGROUND * 540

    for y in range(frame.height):
        x = frame.row(y).find(line)

        if x >= 0:
            return x // 3, y

    return None


def open_properties(desktop, *selection):
    started = time.monotonic_ns()
    desktop.key(*selection, "Alt+Return")

    with deadline("Properties did not open a new window"):
        first_map(desktop, rb'app_id=Some\("files"\)', started)


def sublabel_matches(frame):
    left, top = properties_origin(frame)
    area = frame.crop(left + 54, top + 632, 231, 29)
    points = [
        (x, y)
        for y in range(area.height)
        for x in range(area.width)
        if bytes(area.pixel(x, y)) != BACKGROUND
    ]
    assert points, "Permission scope sublabel is missing"
    x, y = zip(*points, strict=True)
    ink = area.crop(min(x), min(y), max(x) - min(x) + 1, max(y) - min(y) + 1)
    assert hashlib.sha256(ink.data).hexdigest() == INTER_SUBLABEL


def action_captions_are_regular(frame, left, top):
    # Count strongly covered pixels inside the two captions at 1.15.
    for label, x, y, width, regular_limit in (
        ("Open", 514, 249, 68, 132),
        ("Change…", 507, 300, 84, 210),
    ):
        crop = frame.crop(left + x, top + y, width, 22)
        solid_ink = sum(red > 170 for red in crop.data[::3])
        assert 60 < solid_ink < regular_limit, f"{label} caption ink: {solid_ink} pixels"


def dropdown_edges_match(frame):
    left, top = properties_origin(frame)

    def edges(y, color):
        row = frame.crop(left + 320, top + y, 300, 1)
        pixels = [x for x in range(row.width) if bytes(row.pixel(x, 0)) == color]

        return min(pixels), max(pixels)

    field = edges(265, bytes.fromhex("2d2f34"))
    popup = edges(346, CARD)
    assert all(abs(a - b) <= 1 for a, b in zip(field, popup, strict=True)), (field, popup)


def fixture(home):
    root = home / "00-Copies"
    entries = root / "entries"
    entries.mkdir(parents=True)
    (entries / "nested").mkdir()
    (entries / "alpha.bin").write_bytes(b"a" * 1536)
    (entries / "nested/beta.bin").write_bytes(b"b" * 2560)
    image = root / "sample.png"
    image.write_bytes(fixture_png(PREVIEW))
    image.chmod(0o600)

    return root, image


def desktop_entry(desktop):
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


def inspect_properties(desktop, root, image, listed, trace, open_row):
    desktop.step("see recursive size and counts in a folder's Properties")
    open_row(desktop, root, listed)

    def usage(count, files, folders):
        expected = f"files-properties bytes={count} files={files} folders={folders} stopped=false"

        with deadline("Properties did not display the selection's size and counts"):
            trace(expected.encode())

    def show(*selection):
        open_properties(desktop, *selection)

    def close():
        desktop.key("Escape")
        trace(b"files-keyboard-main")

    def at(x, y, *, frame=None):
        if frame is None:
            frame = desktop.until_frame(lambda shot: properties_origin(shot) is not None)

        left, top = properties_origin(frame)
        click(desktop, left + round(x * 1.15), top + round(y * 1.15))

    def checksum(y, file, digest):
        at(475, y)

        with deadline("Properties did not calculate the selected checksum"):
            trace(b"files-properties-checksum-saved")

        at(475, y)

        with deadline("Properties did not publish the copied checksum"):
            trace(b"files-clipboard set")

        actual = desktop.run("wl-paste", "--type", "text/plain").strip()
        assert actual == digest(file.read_bytes()).hexdigest().encode()

    def capture(name, tab, *, popup=False):
        def ready(shot):
            if (origin := properties_origin(shot)) is None:
                return False

            left, top = origin
            underline = shot.crop(left + round((62 + 112 * tab) * 1.15), top + 190, 24, 4)

            if ACCENT * 20 not in underline.data:
                return False

            if popup:
                search = shot.crop(left + round(335 * 1.15), top + round(253 * 1.15), 200, 8)
                return FOCUS * 50 in search.data

            return True

        with deadline(f"Properties did not render {name}"):
            return desktop.until_frame(ready)

    show("Home")
    usage(4096, 2, 1)
    desktop.key("Ctrl+Tab")
    trace(b"files-properties-frame tab=Permissions")
    folder_permissions = capture("permissions", 1)
    desktop.step("see the Inter glyph pixels in the enclosed-items sublabel")
    sublabel_matches(folder_permissions)
    at(42, 534, frame=folder_permissions)
    at(42, 534)
    desktop.step("dismiss Properties through the window manager")
    left, top = properties_origin(folder_permissions)
    title_corner = folder_permissions.crop(left + 596, top + 11, 37, 36)
    assert title_corner.data == BACKGROUND * (37 * 36), "Properties has a titlebar close button"
    at(530, 25)
    desktop.key("Ctrl+Tab")
    trace(b"files-properties-frame tab=Details")
    desktop.key("Alt+F4")
    trace(b"files-keyboard-main")

    desktop.step("rename an image from its Properties thumbnail")
    show("End")
    image_size = image.stat().st_size
    usage(image_size, 1, 0)

    with deadline("Properties did not render the image thumbnail"):
        desktop.until_frame(lambda frame: bytes(PREVIEW) * 55 in frame.data)

    general = capture("general", 0)
    desktop.step("read the end of a long containing folder path")
    left, top = properties_origin(general)
    # Letters in the path suffix reach above the dots of a tail ellipsis.
    path_end = general.crop(left + 468, top + 253, 8, 10)
    assert max(path_end.data) > 90, "The containing folder name was truncated from the end"
    desktop.step("see regular-weight Open and Change captions in Properties")
    action_captions_are_regular(general, left, top)

    selected = desktop.until_frame(
        lambda frame: field_caret(frame, FOCUS) is not None,
        trigger=lambda: at(150, 73, frame=general),
    )
    initial = field_caret(selected, FOCUS)

    with deadline("Home did not move the Properties caret to the start"):
        start = desktop.until_frame(
            lambda frame: (caret := field_caret(frame, FOCUS)) is not None and caret < initial,
            trigger=lambda: desktop.key("Home"),
        )

    left = field_caret(start, FOCUS)
    desktop.key("Ctrl+a")
    desktop.text("wrong")

    with deadline("Cut did not move the Properties caret to the start"):
        desktop.until_frame(
            lambda frame: field_caret(frame, FOCUS) == left,
            trigger=lambda: desktop.key("Shift+Home", "Ctrl+x"),
        )

    trace(b"files-clipboard set")
    assert desktop.run("wl-paste", "--type", "text/plain").strip() == b"wrong"

    with deadline("Paste did not move the Properties caret from the start"):
        desktop.until_frame(
            lambda frame: (caret := field_caret(frame, FOCUS)) is not None and caret > left,
            trigger=lambda: desktop.key("Ctrl+v"),
        )

    with deadline("Shift+Home did not select the pasted Properties name"):
        desktop.until_frame(
            lambda frame: field_caret(frame, FOCUS, selection=SELECTION) == left,
            trigger=lambda: desktop.key("Shift+Home"),
        )

    desktop.text("sample.png")
    desktop.key("Escape")
    assert image.is_file()
    desktop.key("F2")
    desktop.text("renamed")
    desktop.key("Return")
    trace(b"files-properties-renamed")
    renamed = root / "renamed.png"
    assert renamed.is_file(), sorted(item.name for item in root.iterdir())
    assert renamed.read_bytes() == fixture_png(PREVIEW) and not image.exists()
    usage(image_size, 1, 0)

    desktop.step("apply the executable permission from Properties")
    at(185, 143)
    trace(b"files-properties-frame tab=Permissions")
    desktop.step("select an owner inside the Permissions dropdown")
    owner = renamed.owner()
    at(445, 225)
    trace(b"files-properties-frame tab=Permissions")
    dropdown_edges_match(capture("owner-dropdown", 1, popup=True))
    desktop.text(owner)
    desktop.key("Return")
    trace(b"files-properties-ownership-saved")
    assert renamed.owner() == owner

    desktop.step("search for a group inside the Permissions dropdown")
    group = renamed.group()
    at(445, 271)
    at(360, 312)
    desktop.pointer("scroll down", "scroll up")
    desktop.text(group)
    desktop.key("Return")
    trace(b"files-properties-ownership-saved")
    assert renamed.group() == group

    for y in (399, 443, 487):
        for x in (283, 388, 493):
            at(x, y)
            at(x, y)

    at(42, 540)
    trace(b"files-properties-frame tab=Permissions")
    at(475, 618)
    trace(b"files-properties-permissions-saved")
    assert renamed.stat().st_mode & 0o777 == 0o700
    usage(image_size, 1, 0)

    desktop.step("read image metadata and calculate a checksum in Details")
    at(295, 143)
    trace(b"files-properties-frame tab=Details")
    capture("details-media", 2)
    checksum(311, renamed, hashlib.sha256)
    checksum(355, renamed, hashlib.md5)

    at(410, 143)
    trace(b"files-properties-frame tab=Storage")

    desktop.step("change the PNG default application from Properties")
    at(70, 143)
    general = capture("general", 0)
    at(475, 269, frame=general)
    desktop.key("Return")
    trace(b"files-default-saved")
    config = configparser.ConfigParser()
    config.read(Path(desktop.env["XDG_CONFIG_HOME"]) / "mimeapps.list")
    assert config["Default Applications"]["image/png"].split(";")[0] == "journey-properties.desktop"

    desktop.step("open the containing folder while Properties stays open")
    at(445, 225)
    listed(root)

    with deadline("Opening the containing folder closed Properties"):
        desktop.key("Ctrl+Tab")
        trace(b"files-properties-frame tab=Permissions")

    close()

    desktop.step("show Checksums at the top for a file with no media")
    note = root / "notes.txt"
    note.write_text("Properties test")
    # Creating and writing the note can deliver separate changes in one frame.
    trace(b"files-update n=")
    show("Home", "Down")
    usage(note.stat().st_size, 1, 0)
    desktop.key("Ctrl+Tab", "Ctrl+Tab")
    trace(b"files-properties-frame tab=Details")
    frame = capture("details-plain", 2)
    left, top = properties_origin(frame)
    assert bytes.fromhex("212328") * 200 in frame.row(top + round(210 * 1.15))
    checksum(227, note, hashlib.sha256)
    checksum(271, note, hashlib.md5)
    close()
    note.unlink()
    trace(b"files-update n=")

    desktop.step("see combined size and counts for a folder and an image")
    show("Home", "Shift+Down")
    usage(4096 + image_size, 3, 2)
    close()
    desktop.key("Alt+Home")
    listed(desktop.home)
    renamed.unlink()
    shutil.rmtree(root / "entries")
