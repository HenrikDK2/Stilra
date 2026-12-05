"""Focus follows mouse: hover focus, held buttons, the off setting, layer surfaces."""

import subprocess as sp


def pointer(s, BIN, *args):
    """One pointer command; returns after wm handled it."""
    sp.run([BIN / "wm-bench", "pointer", *map(str, args)], env=s.env, stdout=sp.DEVNULL, check=True)


def hover(session, line, BIN, FOCUS, DIM):
    with session() as s:
        older = s.client(31)
        newer = s.client(63)
        s.pixels((0, 0, FOCUS), (160, 0, DIM))

        pointer(s, BIN, "move", 200, 120)
        s.pixels((160, 0, FOCUS), (0, 0, DIM))
        s.send("z")
        line(older.stderr, b"key 44")

        # The swap moves windows under a still pointer: focus stays with the window.
        s.send("Super+Shift+Left")
        s.pixels((0, 0, FOCUS), (160, 0, DIM))
        s.send("x")
        line(older.stderr, b"key 45")

        # Real motion afterwards moves focus again.
        pointer(s, BIN, "move", 210, 130)
        s.pixels((160, 0, FOCUS), (0, 0, DIM))
        s.send("c")
        line(newer.stderr, b"key 46")
        s.finish()


def held_button(session, line, BIN, FOCUS, DIM):
    with session() as s:
        s.client(31)
        s.client(63)
        pointer(s, BIN, "move", 80, 120)
        pointer(s, BIN, "button", "left", "down")
        pointer(s, BIN, "move", 240, 120)
        s.pixels((0, 0, FOCUS), (160, 0, DIM))
        pointer(s, BIN, "button", "left", "up")
        s.pixels((0, 0, FOCUS), (160, 0, DIM))
        pointer(s, BIN, "move", 242, 121)
        s.pixels((160, 0, FOCUS), (0, 0, DIM))
        s.finish()


def disabled(session, line, BIN, FOCUS, DIM):
    with session(config="focus-follows-mouse = no\n") as s:
        s.client(31)
        s.client(63)
        pointer(s, BIN, "move", 200, 120)
        pointer(s, BIN, "move", 210, 130)
        s.pixels((0, 0, FOCUS), (160, 0, DIM))
        pointer(s, BIN, "button", "left", "down")
        pointer(s, BIN, "button", "left", "up")
        s.pixels((160, 0, FOCUS), (0, 0, DIM))
        s.finish()


def layer(session, line, BIN, HELPER, FOCUS):
    with session(config="gaps {\n outer = 4\n}\n") as s:
        window = s.client(40)
        rail = s.process([HELPER, "255", "rail"], stderr=sp.PIPE)
        line(rail.stderr, b"rail mapped")
        pointer(s, BIN, "move", 12, 30)
        pointer(s, BIN, "move", 14, 32)
        s.send("z")
        line(window.stderr, b"key 44")
        s.pixels((84, 12, FOCUS))
        s.finish()


def close_spares_layer(session, line, BIN, HELPER):
    """`close` with a layer surface focused closes the window and never the layer."""
    with session(config="gaps {\n outer = 4\n}\n") as s:
        window = s.client(40)
        rail = s.process([HELPER, "255", "rail"], stderr=sp.PIPE)
        line(rail.stderr, b"rail mapped")
        pointer(s, BIN, "move", 12, 30)
        pointer(s, BIN, "button", "left", "down")
        pointer(s, BIN, "button", "left", "up")
        line(rail.stderr, b"entered")

        s.send("Super+d")
        s.send("z")
        seen = line(rail.stderr, b"key 44|layer closed")
        assert b"key 44" in seen, seen
        assert window.wait() == 0
        assert rail.poll() is None
        s.finish()
