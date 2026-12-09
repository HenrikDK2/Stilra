"""Dock preview peek: hovering a preview of a covered window fades the windows above it.

Four floating foot windows share the screen centre: A1 (largest) under A2 (same app), B and
the wide C on top, so C sticks out past A1 on both sides. Hovering A1's card must fade B, C
and A2 to a low opacity and show A1 in place, hovering A2's card cross-fades, leaving
restores the exact frame, clicking a card raises its window without a stacking or opacity
jump, and hovering a window nothing covers changes nothing outside the dock.
"""

import time
from contextlib import ExitStack

from dock_preview_grid import GRID, center, color_box
from files_cases import click
from frame_settle import latest_name
from visuals import config_edit, deadline, focused_bounds
from window_tiling import client

WALLPAPER = (34, 96, 142)
FADED = 0.08
RAIL = 83
TILE_X = 41
TILE_PITCH = 56

A1, A2, B, C = (224, 56, 120), (67, 175, 96), (231, 141, 54), (52, 92, 214)
SIZES = {"a": ((A1, 900, 560), (A2, 600, 380)), "b": ((B, 400, 260),), "c": ((C, 1100, 140),)}


def spawn(stack, desktop, app, color, width, height):
    argv = ["foot", "-a", f"journey-peek-{app}", "-w", f"{width}x{height}"]
    argv += ["-o", "colors-dark.background=%02x%02x%02x" % color]
    client(stack, desktop, argv, f"journey-peek-{app}".encode())


def bounds(frame, color):
    """Bounding box of the pixels of `color` outside the dock column."""
    stripe = bytes(color) * 8
    rows = []

    for y in range(frame.height):
        line = frame.row(y)
        start = line.find(stripe, 3 * RAIL)

        if start >= 0:
            rows.append((y, start // 3, line.rfind(stripe) // 3 + 8))

    if not rows:
        return None

    return min(r[1] for r in rows), rows[0][0], max(r[2] for r in rows), rows[-1][0] + 1


def distance(pixel, color):
    return sum(abs(a - b) for a, b in zip(pixel, color))


def mixed(color, under, share):
    return tuple(round(c * share + u * (1 - share)) for c, u in zip(color, under))


class Peek:
    def __init__(self, desktop):
        self.desktop = desktop

        def laid_out(frame):
            found = [bounds(frame, color) for color in (A1, A2, B, C)]

            return found if all(found) else None

        with deadline("the four windows never settled"):
            frame = desktop.until_frame(laid_out)

        self.a1, self.a2, self.b, self.c = laid_out(frame)
        cx, cy = center(self.a1)
        self.points = {
            "centre": (cx, cy),  # under every cover
            "b": (cx, cy + 100),  # under B and A2 only
            "a2": (cx + 250, cy + 150),  # A2 over A1
            "a1": (cx + 380, cy + 240),  # A1 alone
            "out": ((self.a1[2] + self.c[2]) // 2, cy),  # C past A1, over the wallpaper
        }
        # The focus outline of the last window still fades in.
        time.sleep(1.0)
        self.rest = desktop.until_frame(lambda frame: True)
        self.rest_sample = self.sample(self.rest)

    def sample(self, frame):
        return {name: frame.pixel(*point) for name, point in self.points.items()}

    def trace(self, trigger, done, *, extra=0):
        """Every frame after `trigger` until `done(sample)` holds, plus `extra` more frames."""
        seen = []
        tail = [extra + 1]

        def settled(frame):
            self.last = frame
            seen.append(self.sample(frame))

            if done(seen[-1]):
                tail[0] -= 1

            return tail[0] <= 0

        try:
            with deadline("the peek never settled"):
                self.desktop.until_frame(settled, trigger=trigger)
        except AssertionError:
            raise AssertionError(("peek never settled", len(seen), seen[:3], seen[-3:]))

        return seen

    def card(self, color):
        """Centre of the preview card showing `color`, once the popup is up."""
        box = color_box(self.desktop.until_frame(lambda frame: color_box(frame, color)), color)

        return center(box)

    def idle(self):
        """Waits out the popup closing, then asserts the desktop stays frame-quiet."""
        for _ in range(16):
            last = latest_name(self.desktop)
            time.sleep(0.25)

            if latest_name(self.desktop) == last:
                break

        self.quiet()

    def quiet(self, seconds=1.0):
        """No frame arrived for `seconds`."""
        last = latest_name(self.desktop)
        time.sleep(seconds)
        assert latest_name(self.desktop) == last, "frames kept coming after the peek ended"


def outside_same(frame, rest, cursor, step=4):
    """Every sampled pixel right of the popup equals the rest frame, bar the pointer."""
    return all(
        frame.pixel(x, y) == rest.pixel(x, y)
        for y in range(0, frame.height, step)
        for x in range(640, frame.width, step)
        if cursor is None or abs(x - cursor[0]) > 48 or abs(y - cursor[1]) > 48
    )


def near(pixel, color, slack=3):
    return distance(pixel, color) <= slack


def steps(values, *, rising):
    """The sequence never reverses by more than rounding noise."""
    return all((b - a if rising else a - b) >= -3 for a, b in zip(values, values[1:]))


def fade_checks(samples):
    centre = [distance(s["centre"], A1) for s in samples]
    out = [distance(s["out"], C) for s in samples]
    assert steps(centre, rising=False), ("overlap did not fade monotonically", centre)
    assert steps(out, rising=True), ("cover did not fade monotonically", out)
    assert len(set(centre)) > 2, ("overlap snapped instead of fading", centre)
    target = mixed(C, WALLPAPER, FADED)
    assert near(samples[-1]["out"], target, 6), (samples[-1]["out"], target)
    assert near(samples[-1]["centre"], A1) and near(samples[-1]["a2"], A1), samples[-1]


def dock_peek(desktop):
    rule = "\napp journey-peek-* {\n floating = yes\n}\n"

    def configure(text):
        return text + "\nanimations {\n enabled = yes\n}\n" + rule

    with config_edit(desktop, configure), ExitStack() as stack:
        desktop.step("open four overlapping floating windows")

        for app, windows in SIZES.items():
            for color, width, height in windows:
                spawn(stack, desktop, app, color, width, height)

        peek = Peek(desktop)
        rest = peek.rest
        desktop.step("peek a covered window from its dock preview")
        tiles = {app: 174 + index * TILE_PITCH for index, app in enumerate("abc")}
        shown = desktop.until_frame(
            lambda frame: color_box(frame, A1) and color_box(frame, A2),
            trigger=lambda: desktop.pointer(f"move {TILE_X} {tiles['a']}"),
        )
        assert shown.crop(*GRID) != rest.crop(*GRID)
        first, second = (center(color_box(shown, color)) for color in (A1, A2))

        samples = peek.trace(
            lambda: desktop.pointer(f"move {first[0]} {first[1]}"),
            lambda s: near(s["centre"], A1) and near(s["out"], mixed(C, WALLPAPER, FADED), 6),
        )
        fade_checks(samples)

        desktop.step("hover the next preview: the peeks cross-fade without a flash")
        samples = peek.trace(
            lambda: desktop.pointer(f"move {second[0]} {second[1]}"),
            lambda s: near(s["centre"], A2),
        )
        assert all(distance(s["centre"], C) > 10 for s in samples), samples
        assert all(distance(s["b"], B) > 10 for s in samples), samples

        desktop.step("leave the preview: the frame outside the dock is restored")
        peek.trace(
            lambda: desktop.pointer("move 1500 900"),
            lambda s: s == peek.rest_sample,
        )
        leave = (1500, 900)

        assert outside_same(peek.last, rest, leave), "peek left traces"
        peek.idle()

        desktop.step("hover a window nothing covers: no frame outside the dock changes")
        desktop.pointer(f"move {TILE_X} {tiles['c']}")
        card = peek.card(C)
        desktop.pointer(f"move {card[0]} {card[1]}")
        time.sleep(0.6)
        frame = desktop.until_frame(lambda frame: True)
        assert outside_same(frame, rest, None), "hovering an uncovered window changed the desktop"

        desktop.step("sweep A, B and out quickly: nothing stays faded or lifted")
        desktop.pointer(f"move {TILE_X} {tiles['a']}")
        shown = desktop.until_frame(lambda f: color_box(f, A1) and color_box(f, A2))
        first, second = (center(color_box(shown, color)) for color in (A1, A2))
        peek.trace(
            lambda: [
                desktop.pointer(f"move {first[0]} {first[1]}"),
                desktop.pointer(f"move {second[0]} {second[1]}"),
                desktop.pointer("move 1500 900"),
            ],
            lambda s: s == peek.rest_sample,
        )
        peek.idle()
        assert outside_same(peek.last, rest, leave), "the sweep left a peek behind"

        desktop.step("click a preview: its window rises without a jump")
        desktop.pointer(f"move {TILE_X} {tiles['a']}")
        frame = desktop.until_frame(lambda frame: color_box(frame, A1))
        first = center(color_box(frame, A1))
        peek.trace(
            lambda: desktop.pointer(f"move {first[0]} {first[1]}"),
            lambda s: near(s["centre"], A1),
        )
        samples = peek.trace(
            lambda: click(desktop, *first),
            lambda s: near(s["out"], C, 2),
        )
        assert all(near(s["centre"], A1) for s in samples), ("stacking flashed", samples)
        assert steps([distance(s["out"], C) for s in samples], rising=False), samples
        final = peek.sample(peek.last)
        assert all(near(final[name], A1) for name in ("centre", "b", "a2", "a1")), final
        assert near(final["out"], C), final
        peek.idle()
