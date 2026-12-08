"""Verify a file whose MIME type only inherits a default opens that default."""

import os
from pathlib import Path

from directory_events import CREATE, DirectoryEvents
from files_drag_trash import click, open_path
from files_views import CARD
from launch_survival import launched_foot
from visuals import deadline


def verify_subtype_default(desktop, folder_back, listed, trace):
    desktop.step("open a subtype file with the default set only for its parent type")
    data = Path(desktop.env["XDG_DATA_HOME"])
    globs = data / "mime/globs2"
    subclasses = data / "mime/subclasses"
    original_globs = globs.read_text()
    globs.write_text(original_globs + "50:text/x-journey-sub:*.jsub\n")
    subclasses.write_text("text/x-journey-sub text/plain\n")
    command = desktop.home / ".parent-command"
    command.write_text(f'echo "$1" > "{desktop.home}/.parent"\nexec /bin/sh\n')
    app = data / "applications/journey-parent.desktop"
    app.write_text(
        "[Desktop Entry]\nType=Application\nName=Journey Parent\n"
        f"Exec=foot -a journey-parent -- /bin/sh {command} %f\n"
    )
    mimeapps = Path(desktop.env["XDG_CONFIG_HOME"]) / "mimeapps.list"
    original = mimeapps.read_text()
    mimeapps.write_text(
        original.replace(
            "[Default Applications]\n",
            "[Default Applications]\ntext/plain=journey-parent.desktop;\n",
            1,
        )
    )
    folder = desktop.home / ".subtype"
    folder.mkdir()
    item = folder / "module.jsub"
    item.write_text("{}\n")
    open_path(desktop, folder, listed)
    marker = desktop.home / ".parent"

    with DirectoryEvents(desktop.home, CREATE) as events:
        with launched_foot(
            desktop,
            "journey-parent",
            lambda: desktop.pointer("move 600 113", *["button left down", "button left up"] * 2),
        ):
            assert os.fsencode(marker.name) in events.names(timeout=5)
            assert marker.read_text().strip() == str(item)

    with deadline("Files context menu did not appear"):
        click(desktop, 600, 113, "right")
        line = trace(b"files-menu-ready", b"child=false")
        desktop.until_frame(lambda frame: frame.pixel(622, 168) == CARD)

    assert b'open="Open with Journey Parent"' in line, line

    with deadline("Files context menu stayed open"):
        desktop.until_frame(
            lambda frame: frame.pixel(622, 168) != CARD,
            trigger=lambda: desktop.key("Escape"),
        )

    mimeapps.write_text(original)
    globs.write_text(original_globs)
    subclasses.unlink()
    app.unlink()
    open_path(desktop, folder_back, listed)
