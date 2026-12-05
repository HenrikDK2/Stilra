"""Capture exclusion flows: excluded content never appears in captured pixels."""

import subprocess as sp

from capture_flow import FULL, Capture, background
from capture_window_flow import HEIGHT, WIDTH, SharedWindow, WindowCapture
from flow_session import HELPER, line, session

# Mask fill in captured RGB: the desktop background.
MASK = bytes([21, 24, 30])


def config(rule, floating="none"):
    exclude = f"screenshare {{\n    exclude {{\n        {rule}\n    }}\n}}\n"

    return exclude + f"app {floating} {{\n    floating = yes\n}}\n"


def where(pixels, grey):
    """Indices of RGB pixels that are exactly `grey`."""
    value = bytes([grey] * 3)

    return {i // 3 for i in range(0, len(pixels), 3) if pixels[i : i + 3] == value}


def bounds(indices, border=2):
    """Bounding box (x0, y0, x1, y1) of pixel indices, grown by the window border."""
    xs = [i % 320 for i in indices]
    ys = [i // 320 for i in indices]

    return min(xs) - border, min(ys) - border, max(xs) + border + 1, max(ys) + border + 1


def capture_exclude_hidden():
    """A topmost excluded window is removed: captured pixels show what lies under it."""
    with session(config=config("app-id = secret.*", "secret.app")) as s:
        patch = background(s, 40)
        s.client(150, "float", "secret.app")
        shown = s.pixels()
        secret = where(shown, 150)
        assert secret, "secret window not on screen"

        capture = Capture(s)
        capture.request()
        rects, pixels = capture.frame()
        assert rects == FULL, rects
        x0, y0, x1, y1 = bounds(secret)
        expected = bytearray(shown)

        for y in range(y0, y1):
            expected[(y * 320 + x0) * 3 : (y * 320 + x1) * 3] = bytes([40]) * ((x1 - x0) * 3)

        assert pixels == bytes(expected)

        # The background changes under the window: the capture shows the change,
        # the screen still shows the window.
        capture.request()
        patch(130, 100, 20, 20, 200)
        rects, pixels = capture.frame()
        assert rects == "130,100,20,20", rects
        assert s.pixels() == shown
        assert where(pixels, 200) == {y * 320 + x for y in range(100, 120) for x in range(130, 150)}
        assert not where(pixels, 150)
        capture.stop()
        s.finish()


def capture_exclude_covered():
    """An excluded window under another window is masked where it shows."""
    with session(config=config("app-id = secret.*", "tool")) as s:
        background(s, 40)
        s.client(150, "tile", "secret.app")
        s.client(90, "float", "tool")
        shown = s.pixels()
        secret = where(shown, 150)
        window = where(shown, 90)
        assert secret and window, "windows not on screen"

        capture = Capture(s)
        capture.request()
        rects, pixels = capture.frame()
        capture.stop()
        s.finish()

    assert rects == FULL, rects
    assert not where(pixels, 150)
    assert where(pixels, 90) == window
    x0, y0, x1, y1 = bounds(window)

    # The floating window, border included, shows; the rest of the tile is masked.
    for index in range(320 * 240):
        x, y = index % 320, index // 320
        inside = x0 <= x < x1 and y0 <= y < y1
        rgb = pixels[index * 3 : index * 3 + 3]
        assert (rgb == shown[index * 3 : index * 3 + 3]) if inside else (rgb == MASK), (x, y)


def capture_exclude_layer():
    """An excluded layer surface over a window is removed; the window shows under it."""
    with session(config=config("layer = flow")) as s:
        background(s, 40)
        s.client(90, "tile")
        s.client(255)
        shown = s.pixels()
        overlay = where(shown, 255)
        assert overlay, "overlay not on screen"

        capture = Capture(s)
        capture.request()
        rects, pixels = capture.frame()
        capture.stop()
        s.finish()

    assert rects == FULL, rects
    assert not where(pixels, 255)

    for index in overlay:
        assert pixels[index * 3 : index * 3 + 3] in (bytes([90] * 3), bytes([40] * 3)), index


def capture_holds_notifications():
    """Keep the toast hidden until the last of two capture sessions stops."""
    with session() as s:
        background(s, 40)
        s.client(255, "notifications")
        shown = s.pixels()
        assert where(shown, 255), "toast missing before capture"

        first = Capture(s)
        second = Capture(s)
        assert not where(s.pixels(), 255), "toast visible during capture"
        first.stop()
        assert not where(s.pixels(), 255), "toast released with capture still active"
        second.stop()
        assert s.pixels() == shown, "toast not released after last capture"
        s.finish()


def capture_exclude_subsurface():
    """A subsurface of an excluded window is excluded with it."""
    with session(config=config("app-id = secret.*")) as s:
        background(s, 40)
        client = s.process([HELPER, "150", "sub", "secret.app"], stderr=sp.PIPE)
        line(client.stderr, b"entered")
        s.send("Escape")
        line(client.stderr, b"cached")
        s.send("Escape")
        line(client.stderr, b"applied")
        shown = s.pixels()
        assert where(shown, 200), "subsurface not on screen"

        capture = Capture(s)
        capture.request()
        rects, pixels = capture.frame()
        capture.stop()
        s.finish()

    assert rects == FULL, rects
    assert pixels == bytes([40]) * (320 * 240 * 3)


def capture_exclude_window():
    """A window capture whose toplevel starts matching a rule is masked whole."""
    rule = "screenshare {{\n    exclude {{\n        app-id = {}\n    }}\n}}\n"

    with session(config=rule.format('"other#1"')) as s:
        window = SharedWindow(s, 60)
        capture = WindowCapture(s)
        capture.request()
        _, pixels = capture.frame()
        assert pixels == bytes(window.image.data)

        # A quoted value matches without its quotes; a `#` after it is a comment.
        (s.path / "config/stilra/config").write_text(rule.format('"shared" # note'))
        line(s.wm.stderr, b"^config ok$")
        capture.request()
        rects, pixels = capture.frame()
        assert rects == f"0,0,{WIDTH},{HEIGHT}", rects
        assert pixels == MASK * (WIDTH * HEIGHT)

        # New commits stay masked.
        capture.request()
        window.patch(40, 50, 60, 10, 200)
        rects, pixels = capture.frame()
        assert rects == "40,50,60,10", rects
        assert pixels == MASK * (WIDTH * HEIGHT)
        capture.stop()
        s.finish()
