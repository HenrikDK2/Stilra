"""ext_background_effect_v1 blur regions in a private headless compositor."""

import math
import subprocess as sp

from flow_session import HELPER, line, session

WIDTH = 320
SIGMA = 14  # blur radius 28 px = 2 sigma
# Glass layer surface: 100x100 at (110, 70), transparent but for two opaque patches.
REGION = (130, 90, 190, 150)  # initial blur region in output pixels
INSIDE_PATCH = (140, 100, 150, 110)
OUTSIDE_PATCH = (202, 110, 208, 116)


def gray(frame, x, y):
    at = (y * WIDTH + x) * 3
    assert frame[at] == frame[at + 1] == frame[at + 2], (x, y, frame[at : at + 3])

    return frame[at]


def inside(box, x, y):
    return box[0] <= x < box[2] and box[1] <= y < box[3]


def edge(x):
    """Gaussian-blurred step from 0 to 255 at x = 160."""
    return 255 * 0.5 * (1 + math.erf((x - 159.5) / (SIGMA * math.sqrt(2))))


def background_blur():
    with session() as s:
        bg = s.process([HELPER, "0", "patch"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(bg.stderr, b"background ready")

        def patch(x, y, w, h, value):
            bg.stdin.write(f"{x} {y} {w} {h} {value}\n".encode())
            bg.stdin.flush()
            line(bg.stderr, b"patch shown")

        patch(160, 0, 160, 240, 255)
        plain = s.pixels()
        glass = s.process([HELPER, "blur"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(glass.stderr, b"capabilities 1$")
        line(glass.stderr, b"blur ready")

        def apply(command):
            glass.stdin.write(f"{command}\n".encode())
            glass.stdin.flush()
            line(glass.stderr, b"blur applied")

        frame = s.pixels()

        # Untouched outside the region; the surface's own pixels stay on top of it.
        for y in range(240):
            for x in range(WIDTH):
                if inside(REGION, x, y):
                    continue

                if inside(OUTSIDE_PATCH, x, y):
                    assert gray(frame, x, y) == 200
                else:
                    assert gray(frame, x, y) == gray(plain, x, y), (x, y)

        assert all(gray(frame, x, y) == 90 for x, y in [(140, 100), (149, 109), (145, 105)])

        # Blurred behind the region: a Gaussian edge, symmetric, within a few levels.
        row = [gray(frame, x, 120) for x in range(130, 190)]
        assert row == sorted(row)
        assert 0 < row[0] and row[-1] < 255
        assert all(abs(gray(frame, x, 120) - edge(x)) <= 10 for x in range(130, 190)), row
        assert abs(gray(frame, 159, 120) + gray(frame, 160, 120) - 255) <= 3
        assert gray(frame, 159, 130) == gray(frame, 159, 120)

        # The region is double-buffered: pending changes wait for the commit.
        apply("pending 40 20 50 60")
        assert s.pixels() == frame
        apply("commit")
        moved = s.pixels()
        assert gray(moved, 135, 120) == 0 and gray(moved, 205, 120) == 255
        assert 128 < gray(moved, 161, 120) < 255

        # The same content again and background changes beside the region
        # recompute nothing: blur samples clamp to the region bounds. A change
        # under the region recomputes the tiles it touches.
        apply("damage")
        patch(0, 0, 20, 20, 200)
        patch(150, 50, 10, 10, 255)
        patch(150, 100, 10, 10, 255)
        assert gray(s.pixels(), 160, 105) > gray(moved, 160, 105)

        # No region, no effect.
        apply("none")
        plain_glass = s.pixels()
        assert gray(plain_glass, 159, 120) == 0 and gray(plain_glass, 160, 120) == 255
        apply("region 20 20 60 60")
        assert 0 < gray(s.pixels(), 135, 120) < 20

        # Destroying the object removes the effect on its commit, and a new
        # object starts empty. A second object for one surface is an error,
        # and the surface leaves with its client.
        apply("destroy")
        assert s.pixels() == plain_glass
        apply("recreate")
        apply("region 20 20 60 60")
        assert 0 < gray(s.pixels(), 135, 120) < 20
        glass.stdin.write(b"duplicate\n")
        glass.stdin.flush()
        line(glass.stderr, b"protocol error")
        assert glass.wait() == 0
        s.pixels((145, 105, 0), (205, 112, 255))
        patch(0, 0, 8, 8, 75)
        s.pixels((4, 4, 75))

        counts = [int(n) for e, n in s.finish() if e == "blur-tiles"]
        # The region's tiles, new bounds rebuild them, both tiles under the change
        # (one event per damaged tile), then two cold rebuilds after the cache
        # was dropped with the effect.
        assert counts == [2, 2, 1, 1, 2, 2], counts


def kde_blur():
    with session() as s:
        bg = s.process([HELPER, "0", "patch"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(bg.stderr, b"background ready")
        bg.stdin.write(b"160 0 160 240 255\n")
        bg.stdin.flush()
        line(bg.stderr, b"patch shown")
        glass = s.process([HELPER, "kde-blur"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(glass.stderr, b"blur ready")

        def apply(command):
            glass.stdin.write(f"{command}\n".encode())
            glass.stdin.flush()
            line(glass.stderr, b"blur applied")

        frame = s.pixels()
        assert 0 < gray(frame, 159, 120) < 255
        assert gray(frame, 159, 80) == 0
        apply("stage-full")
        apply("surface-commit")
        assert s.pixels() == frame
        apply("blur-commit")
        assert s.pixels() == frame
        apply("surface-commit")
        assert 0 < gray(s.pixels(), 159, 80) < 255
        apply("unset")
        frame = s.pixels()
        assert gray(frame, 159, 120) == 0 and gray(frame, 160, 120) == 255
        s.finish()
