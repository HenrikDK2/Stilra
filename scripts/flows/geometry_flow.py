"""Window geometry and client cursor flows on a 320 by 240 headless output.

`proto-geometry` is a CSD toplevel: a 100x100 buffer with a 10 px shadow around an
80x80 window announced with `xdg_surface.set_window_geometry`. `proto-cursor-surface`
sets client cursor surfaces with `wl_pointer.set_cursor`."""

import subprocess as sp

from client_protocol_flows import pointer_stream
from flow_session import HELPER, line, session

SCALE_150 = "output {\n scale = 1.5\n}\n"
SHADOW = bytes([95] * 3)
WINDOW = bytes([200] * 3)


def client(s, mode, *ready):
    process = s.process([HELPER, mode], stdin=sp.PIPE, stderr=sp.PIPE)

    for text in ready:
        line(process.stderr, text.encode())

    return process


def extent(frame, points):
    """First and last coordinate along `points` (pixels in one row or column)
    that differ from the first one, the output background."""
    background = points[0]
    shown = [i for i, pixel in enumerate(points) if pixel != background]

    return shown[0], shown[-1]


def window_box(frame, y, x, border, size, soft=0):
    """Asserts the window drawn around the center column `x` and row `y`: a
    `border` px outline hugging `size` px of window, no shadow. Returns its
    left and top edge."""
    row = [bytes(frame.row(y)[i * 3 : i * 3 + 3]) for i in range(frame.width)]
    column = [frame.pixel(x, i) for i in range(frame.height)]
    left, right = extent(frame, row)
    top, bottom = extent(frame, [bytes(pixel) for pixel in column])
    outer = size + 2 * border  # `soft` edge pixels blend with the shadow when resampled

    assert (right - left + 1, bottom - top + 1) == (outer, outer), (left, right, top, bottom)
    outline = row[left]
    assert outline not in (WINDOW, SHADOW), outline

    for i in range(border):
        assert row[left + i] == outline and row[right - i] == outline, i

    for i in range(left + border + soft, right + 1 - border - soft):
        assert row[i] == WINDOW, (i, row[i])

    # The shadow lies outside the window geometry and is never drawn.
    assert SHADOW not in frame.data

    return left, top


def border():
    """The border hugs the window geometry, not the shadow around it."""
    with session() as s:
        client(s, "proto-geometry", "geometry ready")
        window_box(s.frame(), 120, 160, 2, 80)
        s.finish()


def border_scaled():
    """At scale 1.5 the 2 logical px border is 3 physical px and the geometry
    is scaled with the buffer: 80 logical px are 120 physical."""
    with session(config=SCALE_150) as s:
        client(s, "proto-geometry", "geometry ready")
        window_box(s.frame(), 120, 160, 3, 120, soft=1)
        s.finish()


def pointer():
    """A click in the shadow passes through; inside the window, pointer
    coordinates count from the buffer corner, so 5 px into the window is 15."""
    with session() as s:
        window = client(s, "proto-geometry", "geometry ready")
        left, top = window_box(s.frame(), 120, 160, 2, 80)
        move = pointer_stream(s)

        # 5 px left of the outline: shadow, outside the window.
        move("move", left - 5, top + 40)
        move("move", left + 2 + 5, top + 2 + 5)
        assert window.stderr.readline() == b"pointer enter 15.00 15.00\n"
        move("move", left - 5, top + 40)
        assert window.stderr.readline() == b"pointer leave\n"
        s.finish()


CURSOR = "cursor-surface"


def cursor_trace(s):
    return [" ".join(row[1:]) for row in s.finish() if row[0] == CURSOR]


def step(client, name):
    client.stdin.write(f"{name}\n".encode())
    client.stdin.flush()
    line(client.stderr, b"cursor step done")


def cursor_surface():
    """A client cursor surface replaces the theme cursor: its pixels and hotspot,
    updates on commit, buffer scale, null surface, and back to the theme on leave."""
    with session() as s:
        move = pointer_stream(s)
        cursor = client(s, "proto-cursor-surface", "cursor ready")
        move("move", 160, 120)
        line(cursor.stderr, b"cursor set")
        step(cursor, "grow")
        step(cursor, "scale")
        step(cursor, "hide")
        cursor.stdin.close()
        assert cursor.wait() == 0
        shown = cursor_trace(s)

    # Sprite size, hotspot and the pixel under it (premultiplied ARGB).
    assert shown == [
        "size=4x3 hotspot=1,2 pixel=ffff0000",
        "size=6x6 hotspot=1,2 pixel=ff0000ff",
        "size=4x4 hotspot=1,2 pixel=ff00ff00",
        "size=1x1 hotspot=0,0 pixel=00000000",
    ], shown


def cursor_surface_scaled():
    """At scale 1.5 the sprite grows with the output; a buffer scale of 2 shrinks it back."""
    with session(config=SCALE_150) as s:
        move = pointer_stream(s)
        cursor = client(s, "proto-cursor-surface", "cursor ready")
        move("move", 160, 120)
        line(cursor.stderr, b"cursor set")
        step(cursor, "scale")
        cursor.stdin.close()
        assert cursor.wait() == 0
        shown = cursor_trace(s)

    # 4x3 at 1.5 is 6x5 (hotspot 1,2 logical is 2,3); 8x8 at buffer scale 2 is 6x6.
    assert shown == [
        "size=6x5 hotspot=2,3 pixel=ffff0000",
        "size=6x6 hotspot=2,3 pixel=ff00ff00",
    ], shown


def named_flows():
    """Window geometry and cursor surface flows by name, for the session-smoke runner."""
    return {
        "geometry-border": border,
        "geometry-border-scaled": border_scaled,
        "geometry-pointer": pointer,
        "cursor-surface": cursor_surface,
        "cursor-surface-scaled": cursor_surface_scaled,
    }
