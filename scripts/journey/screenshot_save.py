"""Save a screenshot region through the editor and check the written PNG."""

import os
import struct

from directory_events import MOVED_TO, DirectoryEvents


def save_region(desktop):
    desktop.step("save screenshot")
    folder = desktop.home / "Pictures/Screenshots"
    folder.mkdir(parents=True, exist_ok=True)

    with DirectoryEvents(folder, MOVED_TO) as events:
        desktop.key("Print")
        desktop.mapped(b'namespace="screenshot"')
        desktop.pointer("drag left 230 230", "move 460 460", "button left up")
        desktop.key(*(["Tab"] * 8), "Return")
        desktop.pointer("drag left 270 270", "move 420 400", "button left up")
        desktop.key("Ctrl+s")
        png = folder / os.fsdecode(next(name for name in events.names() if name.endswith(b".png")))

    content = png.read_bytes()
    assert content[:8] == b"\x89PNG\r\n\x1a\n"
    assert struct.unpack_from(">II", content, 16) == (230, 230)
    assert png.stat().st_mode & 0o777 == 0o600

    return png
