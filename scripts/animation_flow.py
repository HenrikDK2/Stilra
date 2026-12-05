"""Window animations on a 320 by 240 headless output: open, close, retile and
workspace slides reach their end state, recorded frames in between stay sane,
`animations = off` is instant, and input reaches a window while it animates."""

from flow_session import line, scratch
from frame_pixels import Frame

LEFT, RIGHT = 90, 200


def recorded(directory):
    """Every software frame wm wrote, in order, then emptied for the next step."""
    paths = sorted(directory.glob("*.ppm"))
    frames = [Frame.parse(path.read_bytes()) for path in paths]

    for path in paths:
        path.unlink()

    return frames


def count(frame, gray):
    return sum(1 for p in frame.data[::3] if p == gray)


def sane(frames, bg, grays):
    """Between the first and last change no frame is blank background, none
    holds unpainted black pixels, and window content of `grays` shows. A frame
    drawn at progress 0 or 1 may show the background alone while a window slides
    in from or out to beyond the screen edge."""
    blank = Frame.solid(320, 240, bg).data

    while frames and frames[0].data == blank:
        frames = frames[1:]

    while frames and frames[-1].data == blank:
        frames = frames[:-1]

    for i, frame in enumerate(frames):
        assert frame.data != blank, f"blank frame {i}"
        assert b"\0\0\0" not in bytes(frame.data), f"black pixel in frame {i}"

    assert any(count(frame, g) for frame in frames for g in grays), "no window content"


def events(trace, kind):
    return [args[1] for args in trace if args[0] == "animation" and args[1].startswith(kind)]


def run(session, bg, focus, dim):
    env = {"WM_TEST_ANIMATIONS": None, "WM_TEST_TIME_SCALE": "8"}

    with scratch() as directory:
        env["WM_TEST_ANIMATION_FRAMES"] = str(directory)

        with session(config="", env=env) as s:
            left = s.client(LEFT)
            s.frame((160, 120, LEFT), (0, 0, focus))
            opening = recorded(directory)
            assert len(opening) >= 2, len(opening)
            centers = [f.pixel(160, 120)[0] for f in opening]
            assert centers == sorted(centers), centers

            right = s.client(RIGHT)
            s.frame((80, 120, RIGHT), (240, 120, LEFT))
            sane(recorded(directory), bg, (LEFT,))

            right.kill()
            line(left.stderr, b"entered")
            s.frame((240, 120, LEFT), (0, 0, focus))
            sane(recorded(directory), bg, (LEFT, RIGHT))

            s.send("Super+2")
            s.frame((160, 120, bg))
            sliding = recorded(directory)
            assert len(sliding) >= 2, len(sliding)
            sane(sliding, bg, (LEFT,))

            s.send("Super+1")
            s.frame((160, 120, LEFT), (0, 0, focus))
            sane(recorded(directory), bg, (LEFT,))
            left.kill()
            trace = s.finish()

    for kind in ("open", "retile", "close", "workspace"):
        started = [e for e in events(trace, kind) if e.endswith(":start")]
        ended = [e for e in events(trace, kind) if e.endswith(":end")]
        assert started and len(started) == len(ended), (kind, started, ended)


def off(session, focus):
    env = {"WM_TEST_ANIMATIONS": None}

    with scratch() as directory:
        env["WM_TEST_ANIMATION_FRAMES"] = str(directory)

        with session(config="animations = off\n", env=env) as s:
            s.client(LEFT)
            final = s.frame((160, 120, LEFT), (0, 0, focus))
            shown = [f for f in recorded(directory) if f.pixel(160, 120) != f.pixel(0, 0)]
            assert shown and all(f.data == final.data for f in shown)
            trace = s.finish()

    assert not [args for args in trace if args[0] == "animation"]


def outline(session):
    """Focus changes fade border colors; only border strips change, content
    and blur caches stay as they are."""
    config = "window {\n blur = 6\n outline-active = #ff0000\n outline-inactive = #0000ff80\n}\n"
    env = {"WM_TEST_ANIMATIONS": None, "WM_TEST_TIME_SCALE": "8"}

    with scratch() as directory:
        env["WM_TEST_ANIMATION_FRAMES"] = str(directory)

        with session(config=config, env=env) as s:
            s.client(LEFT)
            s.client(RIGHT)
            before = s.frame((0, 0, b"\xff\x00\x00"))
            recorded(directory)
            s.send("Super+Right")
            after = s.frame((160, 0, b"\xff\x00\x00"))
            fading = recorded(directory)
            assert len(fading) >= 2, len(fading)
            strips = border_pixels([(0, 0, 160, 240), (160, 0, 160, 240)])

            for frame in [*fading, after]:
                pairs = enumerate(zip(before.data, frame.data))
                changed = {i // 3 for i, (a, b) in pairs if a != b}
                assert changed <= strips, sorted(changed - strips)[:4]

            assert before.pixel(1, 120) != after.pixel(1, 120)
            trace = s.finish()

    fades = [i for i, args in enumerate(trace) if args[0] == "animation" and "focus:" in args[1]]
    start = fades[0]
    assert not [args for args in trace[start:] if args[0] in ("blur", "blur-tiles")]


def border_pixels(tiles):
    """Pixel indices of the 2 px border strips of each `(x, y, w, h)` tile."""
    pixels = set()

    for x, y, w, h in tiles:
        for py in range(y, y + h):
            for px in range(x, x + w):
                if px < x + 2 or px >= x + w - 2 or py < y + 2 or py >= y + h - 2:
                    pixels.add(py * 320 + px)

    return pixels


def input_during(session):
    """A new window has focus and keys at once, while it still animates."""
    with session(config="", env={"WM_TEST_ANIMATIONS": None}) as s:
        p = s.client(LEFT)
        s.send("a")
        line(p.stderr, b"^key 30$")
        s.finish()
        stamped = [raw.split(maxsplit=2) for raw in (s.path / "trace").read_text().splitlines()]

    def first(event, test):
        matching = [int(ns) for ns, name, arg in stamped if name == event and test(arg)]

        return min(matching, default=None)

    started = first("animation", lambda arg: arg.startswith("open:") and arg.endswith(":start"))
    ended = first("animation", lambda arg: arg.startswith("open:") and arg.endswith(":end"))
    pressed = first("key_in", lambda arg: arg == "30:1")
    assert started is not None and pressed is not None, stamped[-12:]
    assert ended is None or pressed < ended, (pressed, ended)


def named_flows(session, bg, focus, dim):
    """Animation flows by name, for the session-smoke runner."""
    return {
        "animations": lambda: run(session, bg, focus, dim),
        "animations-off": lambda: off(session, focus),
        "animation-input": lambda: input_during(session),
        "animation-outline": lambda: outline(session),
    }
