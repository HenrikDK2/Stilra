"""Verify the film-strip frame on video thumbnails, and its absence on photos.

The video frame comes from a seeded freedesktop shared-cache entry, the first lookup, so no
decoder runs and the file's contents are never decoded.
"""

import hashlib
import os
import struct
import time
import zlib
from pathlib import Path
from urllib.parse import quote

from captures import capture, scale
from files_fixture import fixture_png
from frame_pixels import rgb_png

FRAME = (230, 90, 40)
PHOTO = (40, 160, 230)
DARK = 26
BAND = 0.17


def shared_entry(env, path, mtime, color):
    """Write a valid shared-cache PNG for `path`, as another file manager would."""
    uri = "file://" + quote(os.fsencode(path), safe="/-._~")
    png = rgb_png(160, 90, [bytes(color) * 160 for _ in range(90)])

    def text(key, value):
        body = b"tEXt" + key + b"\0" + value
        return struct.pack(">I", len(body) - 4) + body + struct.pack(">I", zlib.crc32(body))

    chunks = text(b"Thumb::URI", uri.encode()) + text(b"Thumb::MTime", str(int(mtime)).encode())
    folder = Path(env["XDG_CACHE_HOME"]) / "thumbnails/normal"
    folder.mkdir(parents=True, exist_ok=True)
    entry = folder / f"{hashlib.md5(uri.encode()).hexdigest()}.png"
    entry.write_bytes(png[:33] + chunks + png[33:])


def dark(pixel):
    return max(pixel) <= DARK


def first_run(frame, color, minimum):
    """Left edge, right edge and row of the first horizontal run of `color`."""
    needle = bytes(color) * minimum

    for y in range(frame.height):
        index = bytes(frame.row(y)).find(needle)

        while index >= 0 and index % 3:
            index = bytes(frame.row(y)).find(needle, index + 1)

        if index >= 0:
            left = index // 3
            right = left + minimum

            while right < frame.width and frame.pixel(right, y) == color:
                right += 1

            return left, right, y

    return None


def extent(frame, color, x, y):
    """Top and bottom row of the `color` column passing through (x, y)."""
    top = bottom = y

    while top > 0 and frame.pixel(x, top - 1) == color:
        top -= 1

    while bottom + 1 < frame.height and frame.pixel(x, bottom + 1) == color:
        bottom += 1

    return top, bottom


def check_film(frame, minimum=40, least=6):
    """Dark bands on both sides with matching, evenly spaced sprocket holes."""
    found = first_run(frame, FRAME, minimum)
    assert found, "video frame not drawn"
    left, right, row = found
    top, bottom = extent(frame, FRAME, (left + right) // 2, row)
    band = max(round((bottom - top + 1) * BAND), 3)
    assert band >= least, f"film band is {band}px"
    columns = []

    for x in (left - band + band // 2, right + band // 2):
        state = [dark(frame.pixel(x, y)) for y in range(top, bottom + 1)]
        holes = sum(1 for before, after in zip(state, state[1:]) if before and not after)
        assert holes >= 2, f"band at x={x} has {holes} sprocket holes"
        assert sum(state) > len(state) * 0.3, f"band at x={x} is not dark"
        columns.append(state)

    assert columns[0] == columns[1], "bands do not mirror each other"


def check_plain(frame):
    found = first_run(frame, PHOTO, 20)
    assert found, "photo not drawn"
    left, right, row = found
    assert not dark(frame.pixel(left - 2, row)), "photo has a film band"
    assert not dark(frame.pixel(right + 1, row)), "photo has a film band"


def inspect_video_thumbnail(desktop, env, config, file_window):
    desktop.step(f"frame video thumbnails as film at scale {scale():g}")
    folder = desktop.home / ".film"
    folder.mkdir()
    clip, photo = folder / "clip.mp4", folder / "photo.png"
    clip.write_bytes(bytes(2048))
    past = time.time() - 600
    os.utime(clip, (past, past))
    shared_entry(env, clip, past, FRAME)
    photo.write_bytes(fixture_png(PHOTO))

    env = {key: value for key, value in env.items() if key != "WM_FILES_TRACE_ARCHIVER_READY"}

    with file_window(desktop, folder, env, config):
        desktop.key("Ctrl+2", "Home")
        check_film(desktop.until_frame(lambda frame: first_run(frame, FRAME, 40) is not None))
        check_plain(desktop.until_frame(lambda frame: first_run(frame, PHOTO, 20) is not None))
        capture(desktop, "video-thumbnail-grid")

        def list_size(frame):
            found = first_run(frame, FRAME, 8)
            return found is not None and found[1] - found[0] < 30

        def watch(key, minimum, least):
            def ready(frame):
                if minimum == 8:
                    return list_size(frame)

                return first_run(frame, FRAME, minimum) is not None

            frame = desktop.until_frame(ready, trigger=lambda: desktop.key(key))
            check_film(frame, minimum, least)

        watch("Ctrl+1", 8, 3)
        capture(desktop, "video-thumbnail-list")
        watch("Ctrl+a", 8, 3)
        capture(desktop, "video-thumbnail-list-selected")
        watch("Ctrl+2", 40, 6)
        capture(desktop, "video-thumbnail-grid-selected")
