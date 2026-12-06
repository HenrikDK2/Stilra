"""Verify the Files selection's properties through the existing desktop flow."""

import configparser
import shutil
import time
from pathlib import Path

from files_fixture import fixture_png
from files_drag_trash import FOCUS
from files_views import SELECTION
from visuals import deadline, field_caret, first_map


PREVIEW = (86, 116, 138)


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
        started = time.monotonic_ns()
        desktop.key(*selection, "Alt+Return")

        with deadline("Properties did not open a new window"):
            first_map(desktop, rb'app_id=Some\("files"\)', started)

    def close():
        desktop.key("Escape")
        trace(b"files-keyboard-main")

    show("Home")
    usage(4096, 2, 1)
    close()

    desktop.step("rename an image from its Properties thumbnail")
    show("End")
    image_size = image.stat().st_size
    usage(image_size, 1, 0)

    with deadline("Properties did not render the image thumbnail"):
        desktop.until_frame(lambda frame: bytes(PREVIEW) * 55 in frame.data)

    selected = desktop.until_frame(
        lambda frame: field_caret(frame, FOCUS) is not None,
        trigger=lambda: desktop.key("F2"),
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
            lambda frame: field_caret(frame, FOCUS, selection=bytes(SELECTION)) == left,
            trigger=lambda: desktop.key("Shift+Home"),
        )

    desktop.text("renamed.png")
    desktop.key("Return")
    trace(b"files-properties-renamed")
    renamed = root / "renamed.png"
    assert renamed.is_file(), sorted(item.name for item in root.iterdir())
    assert renamed.read_bytes() == fixture_png(PREVIEW) and not image.exists()
    usage(image_size, 1, 0)

    desktop.step("apply the executable permission from Properties")
    desktop.key("Ctrl+Tab")
    trace(b"files-properties-frame tab=Permissions")
    desktop.key("Alt+x", "Return")
    trace(b"files-properties-permissions-saved")
    assert renamed.stat().st_mode & 0o777 == 0o700
    usage(image_size, 1, 0)

    desktop.step("change the PNG default application from Properties")
    desktop.key("Ctrl+Shift+Tab", "Alt+c", "Return")
    trace(b"files-default-saved")
    config = configparser.ConfigParser()
    config.read(Path(desktop.env["XDG_CONFIG_HOME"]) / "mimeapps.list")
    assert config["Default Applications"]["image/png"].split(";")[0] == "journey-properties.desktop"
    close()

    desktop.step("see combined size and counts for a folder and an image")
    show("Home", "Shift+Down")
    usage(4096 + image_size, 3, 2)
    close()
    desktop.key("Alt+Home")
    listed(desktop.home)
    renamed.unlink()
    shutil.rmtree(root / "entries")
