"""Panel LIVE chip, Sharing popover and saved permissions: wm, panel and the test portal."""

import re

from flow_session import line
from panel_app_flow import config
from panel_drawer_flow import click, frame, pixel
from share_portal import portal_session

SIZE = "640x720"
WIDTH = 640
HEIGHT = 720
# Light theme `rec` token; the chip fill is opaque.
REC = bytes.fromhex("d23a40")
# `popover` token set by `config()`.
POPOVER = bytes.fromhex("493366")
GRANT = "0123456789abcdef0123456789abcdef"

# Body-space button rectangles of the popover pages (packages/panel/panel/src/live/popover.rs).
SESSION_STOP = (252, 50, 56, 22)
VIEWER_STOP = (260, 90, 48, 20)
FIRST_REVOKE = (244, 54, 64, 24)
SAVED_FOOTER = (8, 102, 304, 28)

ANCHOR = re.compile(rb"xdg_positioner@\d+\.set_anchor_rect\(0, (\d+),")
CONFIGURE = re.compile(rb"xdg_popup@\d+\.configure, \((\d+), (\d+), 332, \d+\)")


def painted(current):
    """The panel's next full-rail paint reached the compositor."""
    line(current.wm.stderr, rb"wl_surface.*\.damage\(0, 0, 72,")
    line(current.wm.stderr, rb"wl_buffer.*release")


def capture_batch(current):
    """The panel received one complete capture batch."""
    line(current.wm.stderr, rb"wm_panel_v1@\d+\.capture_done")


def box(pixels, color, left, right):
    """Bounding box (x0, y0, x1, y1) of `color` between columns, or None."""
    found = [
        (x, y)
        for y in range(HEIGHT)
        for x in range(left, right)
        if pixel(pixels, x, y, WIDTH) == color
    ]

    if not found:
        return None

    xs, ys = [x for x, _ in found], [y for _, y in found]

    return min(xs), min(ys), max(xs), max(ys)


def press(current, rect, origin):
    """Click the center of a popover button."""
    x, y, width, height = rect
    click(current, str(origin[0] + x + width // 2), str(origin[1] + y + height // 2))


def popup_ready(current, chip, height):
    """Wait for a popover of `height`, painted; returns its body origin in output pixels.

    The rail's output margin is the chip's output position minus its surface position
    (x 9 in the rail; y from the anchor rectangle). The 12 px notch precedes the body.
    """
    line(current.wm.stderr, rb"xdg_positioner@\d+\.set_size\(332, %d\)" % height)
    anchor = int(ANCHOR.search(line(current.wm.stderr, ANCHOR.pattern)).group(1))
    configure = CONFIGURE.search(line(current.wm.stderr, CONFIGURE.pattern))
    left, top = int(configure.group(1)), int(configure.group(2))
    line(current.wm.stderr, rb"wl_surface.*\.damage\(0, 0, 332, %d\)" % height)
    line(current.wm.stderr, rb"wl_buffer.*release")

    return chip[0] - 9 + left + 12, chip[1] - anchor + top


def open_popover(current, chip, height):
    click(current, str((chip[0] + chip[2]) // 2), str((chip[1] + chip[3]) // 2))

    return popup_ready(current, chip, height)


def live_session():
    return portal_session(
        "--size",
        SIZE,
        config=config("2367ba"),
        env={"WM_BENCH_SIZE": SIZE, "WAYLAND_DEBUG": "client"},
    )


def start_stream(portal):
    portal.ok("source out output WM-1")
    portal.negotiate("session main out 1 0 0 0 obs OBS")


def share_live_chip():
    """Chip appears with a stream, the popover lists it and its viewer, Stop ends it."""
    with live_session() as (s, portal):
        # Binding sends the empty batch; the rail has no chip.
        capture_batch(s)
        painted(s)
        assert box(frame(s), REC, 0, 100) is None

        start_stream(portal)
        capture_batch(s)
        painted(s)
        chip = box(frame(s), REC, 0, 100)
        assert chip is not None
        assert (chip[2] - chip[0] + 1) * (chip[3] - chip[1] + 1) > 1000

        origin = open_popover(s, chip, 138)
        assert pixel(frame(s), origin[0] + 160, origin[1] + 6, WIDTH) == POPOVER

        # An extra PipeWire viewer adds one row; its Stop reaches the portal.
        portal.ok("viewer main 7 vlc")
        origin = popup_ready(s, chip, 162)
        press(s, VIEWER_STOP, origin)
        assert portal.cmd("await stop-viewer").endswith("stop-viewer:main:7")

        portal.ok("unviewer main 7")
        origin = popup_ready(s, chip, 138)
        press(s, SESSION_STOP, origin)
        assert portal.cmd("await stopped").startswith("event stopped:main:")
        capture_batch(s)
        painted(s)
        assert box(frame(s), REC, 0, 100) is None
        trace = s.finish()

    stops = [row for row in trace if row[0] == "capture-stop"]
    assert any("reason=user" in row for row in stops), stops


def share_live_saved():
    """Saved permissions page lists a grant; Revoke asks the portal to delete it."""
    with live_session() as (s, portal):
        capture_batch(s)
        painted(s)
        # Revoke goes to the portal that said ready.
        portal.ok("ready")
        portal.ok(f"grant {GRANT} org.obsproject.Studio Screen_1 2")
        start_stream(portal)
        capture_batch(s)
        painted(s)
        chip = box(frame(s), REC, 0, 100)
        origin = open_popover(s, chip, 138)

        press(s, SAVED_FOOTER, origin)
        origin = popup_ready(s, chip, 100)
        press(s, FIRST_REVOKE, origin)
        assert portal.cmd("await revoke").endswith(f"revoke:{GRANT}")

        # The portal confirms; the list is empty and the page shrinks.
        portal.ok(f"ungrant {GRANT}")
        popup_ready(s, chip, 92)
        s.finish()
