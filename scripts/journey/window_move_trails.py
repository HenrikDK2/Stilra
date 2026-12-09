"""Super+drag a focused floating window: no frame keeps a trail of old border edges.

The focus border is a unique color. A clean frame holds exactly the dragged window's
horizontal strokes (top and bottom bands); every older position the compositor failed to
repaint shows as an extra band of that color, as photographed on hardware. The drag runs
in SDR and again on an HDR output, where the border color is sampled from the frame.
"""

import re
from pathlib import Path
from contextlib import ExitStack

from drag_cadence import held_drag
from frame_pixels import CHANNELS
from frame_settle import quiet_frame
from hdr_parity import hdr_config
from visuals import config_edit, deadline, focus_outline, outline
from window_tiling import FOOT, FOOT_MAP, client

LONG = 24
# No frame for this long: the latest move or mode switch has finished drawing.
QUIET = 0.5
# (dx, dy) per move; down, up, diagonal, each slow then fast.
STEPS = (
    [(0, 6)] * 8 + [(0, -6)] * 8 + [(5, 5)] * 8 + [(0, 40)] * 4 + [(0, -40)] * 4 + [(60, 40)] * 3
)


def bands(frame, color):
    """Row ranges whose pixels hold a long run of the border `color` bytes."""
    # HDR codes carry dither in the low bits: compare them quantized.
    table = bytes(value & 0xF8 for value in range(256)) if frame.sample_size == 2 else None
    color = color.translate(table) if table else color
    run = re.compile(b"(?:" + re.escape(color) + b"){%d,}" % LONG)
    pixel = CHANNELS * frame.sample_size
    found = []
    data = bytes(frame.data)
    data = data.translate(table) if table else data

    for y in candidate_rows(data, frame.stride, color * LONG):
        row = data[y * frame.stride : (y + 1) * frame.stride]

        if any(match.start() % pixel == 0 for match in run.finditer(row)):
            if found and found[-1][1] == y - 1:
                found[-1][1] = y
            else:
                found.append([y, y])

    return found


def candidate_rows(data, stride, needle):
    """Rows, in order, holding `needle` within the row: the only rows a run can match in.

    One C-level scan of the whole frame replaces a regex pass over every row; most rows
    hold no border color at all.
    """
    at = data.find(needle)

    while at >= 0:
        y = at // stride
        end = (y + 1) * stride

        if at + len(needle) <= end:
            yield y
            at = data.find(needle, end)
        else:
            at = data.find(needle, at + 1)


def newest(desktop):
    """The newest frame once frames stopped arriving: a move or mode switch has drawn."""
    return quiet_frame(desktop, "", 0, QUIET)


def drag(desktop, start, color):
    """Bands beyond the settled window's own in each frame after a move."""
    x, y = start
    bad = []
    expected = len(bands(newest(desktop), color()))
    assert expected, "the focus mark is not visible before the drag"

    def seen(frame):
        found = bands(frame, color())

        if len(found) > expected:
            bad.append(found)

        return True

    with held_drag(desktop, "left", start) as send:
        for dx, dy in STEPS:
            x, y = x + dx, y + dy
            desktop.until_frame(seen, trigger=lambda: send(f"move {x} {y}"))

        seen(newest(desktop))

    return bad


GLASS = """
app journey-glass {
 floating = yes
 opacity = 75%
 blur = 28
}
"""


def style_edit(style, extra=""):
    def edit(config):
        config = re.sub(
            r"(?m)^focus-indicator-style\s*=.*$", f"focus-indicator-style = {style}", config
        )

        return focus_outline(config) + extra

    return edit


def scene(desktop, glass, style):
    """Drag foot in SDR then HDR; with `glass`, across a translucent blurred Alacritty.

    The `outline` style marks focus with the border, `handle` with a bar that grows above
    the window's top edge (the default style, shown while the modifier is held).
    """
    mark = 150 if style == "handle" else 1300

    with ExitStack() as stack:
        if glass:
            args = ["alacritty", "--class", "journey-glass", "-e", "cat"]
            client(stack, desktop, args, b"journey-glass")

        client(stack, desktop, FOOT, FOOT_MAP)
        desktop.key("Super+t")
        box = outline(desktop, "foot did not float", lambda box: box[2] - box[0] < mark)
        sdr = bytes((253, 19, 183))
        # The handle sits on the top edge: grab the window below it.
        y = box[1] + 40 if style == "handle" else (box[1] + box[3]) // 2
        start = ((box[0] + box[2]) // 2, y)
        bad = drag(desktop, start, lambda: sdr)
        assert not bad, f"SDR {style} kept stale bands (glass={glass}): {bad[:3]}"

        box = outline(desktop, "foot lost its focus mark after the drag")
        hdr = {}

        with config_edit(desktop, hdr_config(hdr=True)):
            with deadline("HDR output did not produce 10-bit frames"):
                desktop.until_frame(lambda frame: frame.maxval == 1023)

            frame = newest(desktop)
            assert frame.maxval == 1023, "HDR output went back to 8-bit frames"
            x, y = (
                (box[0] + box[2]) // 2,
                box[1] + 40 if style == "handle" else (box[1] + box[3]) // 2,
            )
            row = (box[1] + box[3]) // 2 if style == "handle" else box[1]
            hdr["color"] = frame.data[frame._offset(x, row) :][: CHANNELS * 2]
            bad = drag(desktop, (x, y), lambda: hdr["color"])
            assert not bad, f"HDR {style} kept stale bands (glass={glass}): {bad[:3]}"


def audited(desktop):
    """Every swapchain image matched the newest frame outside its stale damage."""
    path = desktop.env.get("WM_TEST_IMAGE_AUDIT")

    if not path:
        return

    lines = Path(path).read_text().splitlines()
    bad = [line for line in lines if line.startswith("bad")]
    assert lines, "no swapchain frame was audited"
    assert not bad, f"{len(bad)} of {len(lines)} audited frames left stale images: {bad[:3]}"


def move_trails(desktop):
    desktop.step("drag a focused floating window and look for stale border edges")

    for style in ("handle", "outline"):
        with config_edit(desktop, style_edit(style)):
            scene(desktop, False, style)

    desktop.step("drag it across a translucent blurred window")

    with config_edit(desktop, style_edit("handle", GLASS)):
        scene(desktop, True, "handle")

    audited(desktop)
