"""Tiled layout and terminal interaction flows."""

import tempfile
from pathlib import Path
from subprocess import PIPE
from flow_session import HELPER, line, session
from frame_pixels import Frame

FOCUS = bytes([68, 164, 218])
DIM = bytes([54, 62, 68])
BG = bytes([21, 24, 30])


def layout():
    with session("--launcher", f"{HELPER} 255") as s:
        a, b = [s.client(i) for i in [31, 63]]
        c = s.client(95, "fullscreen")
        s.send("Super+Shift+1")
        tiled = s.pixels((0, 0, FOCUS), (4, 4, 95), (164, 4, 63), (164, 124, 31))

        for leave in ("2", "Super+f"):
            s.send("1")
            line(c.stderr, rb"^configure 320x240 fullscreen=true$")
            assert s.pixels() == bytes([95]) * len(tiled)
            s.send(leave)
            line(c.stderr, rb"^configure 156x236 fullscreen=false$")
            assert s.pixels() == tiled

        s.send("Super+f", "Super+Right", "Super+Shift+Right")
        s.pixels((0, 0, 95), (319, 239, 95))
        s.send("Super+f")
        s.pixels((0, 0, FOCUS), (4, 4, 95))

        for key, x, y in [
            ("Left", 0, 0),
            ("Right", 160, 0),
            ("Down", 160, 120),
            ("Down", 160, 120),
            ("Up", 160, 0),
            ("Left", 0, 0),
        ]:
            s.send("Super+" + key)
            s.pixels((x, y, FOCUS))

        for key, point in [
            ("Right", (164, 4)),
            ("Down", (164, 124)),
            ("Up", (164, 4)),
            ("Left", (4, 4)),
        ]:
            s.send("Super+Shift+" + key)
            s.pixels((*point, 95))

        s.send("Super+Shift+2")
        s.pixels((4, 4, 63), (164, 4, 31))
        s.send("Super+2")
        s.pixels((0, 0, FOCUS), (310, 230, 95))
        s.send("Super+f")
        line(c.stderr, b"fullscreen")
        s.pixels((0, 0, 95), (319, 239, 95))
        s.send("Super+f")
        s.pixels((0, 0, FOCUS))

        for number in "34567890":
            s.send("Super+Shift+" + number)
            s.pixels((4, 4, BG))
            s.send("Super+" + number)
            s.pixels((4, 4, 95))

        s.send("b")
        line(c.stderr, b"key 48")
        s.send("Super+space")
        launcher_log = s.app_log(HELPER.name)
        line(launcher_log, b"entered")
        s.pixels((160, 120, 255), (0, 0, DIM))
        s.send("a")
        line(launcher_log, b"key 30")
        s.send("Escape")
        line(c.stderr, b"entered")
        s.pixels((0, 0, FOCUS), (160, 120, 95))
        s.send("Super+1", "Super+Right", "a")
        line(a.stderr, b"key 30")
        s.send("Super+Left", "Super+d")
        assert b.wait() == 0
        line(a.stderr, b"entered")
        s.send("Alt+F4")
        assert a.wait() == 0
        actions = s.finish()
        assert sum(k == "map" for k, v in actions) == 3
        assert actions.count(["fullscreen", "3"]) == 2
        assert ["unfullscreen", "3"] in actions
        assert {v for k, v in actions if k == "action"} >= {
            "focus",
            "swap",
            "send",
            "workspace",
            "fullscreen",
            "launcher",
            "close",
            "exit",
        }
        assert ("focus", "0") in map(tuple, actions)

    with session() as s:
        c = s.process([HELPER, "95", "fullscreen-initial"], stderr=PIPE)
        line(c.stderr, rb"^configure 320x240 fullscreen=true$")
        line(c.stderr, b"entered")
        assert s.pixels() == bytes([95]) * (320 * 240 * 3)
        s.send("2")
        line(c.stderr, rb"^configure 316x236 fullscreen=false$")
        s.pixels((0, 0, FOCUS), (4, 4, 95))
        paths = [r[1] for r in s.finish() if r[0] == "present"]
        assert paths == ["path=compose", "path=direct", "path=compose"], paths

    with session() as s:
        c = s.process([HELPER, "95", "fullscreen-initial", "region-gap"], stderr=PIPE)
        line(c.stderr, b"entered")
        assert s.pixels() == bytes([95]) * (320 * 240 * 3)
        assert ["present", "path=direct"] not in s.finish()

    print(
        "layout, directional focus and swaps, ten workspaces, fullscreen, layer input and close passed"
    )


def layouts():
    with tempfile.TemporaryDirectory(prefix="wm-layout-config-") as directory:
        config = Path(directory) / "layouts"
        config.write_text("""# widescreen
layout centered {
 columns = 25% 50% 25%
 fill = middle, left, right
 extra = right
 empty = keep
}
layout collapse {
 columns = 1 2 1
 fill = 2nd, 1st, 3rd
}
layout repeats {
 columns = 1 2 1
 fill = 2,2,1
 extra = 1
 empty = keep
}
""")

        with session("--config", str(config)) as s:
            s.client(31)
            s.pixels((0, 0, BG), (80, 0, FOCUS), (82, 2, 31), (239, 239, FOCUS), (240, 0, BG))
            s.send("Super+Tab")
            s.pixels((0, 0, FOCUS), (319, 239, FOCUS))
            s.send("Super+2")
            s.client(11)
            s.pixels((0, 0, BG), (80, 0, FOCUS))
            s.send("Super+1")
            s.pixels((0, 0, FOCUS), (319, 239, FOCUS))
            s.client(63)
            s.pixels((0, 0, DIM), (105, 0, DIM), (106, 0, FOCUS), (110, 8, 63))
            s.send("Super+Shift+Tab")
            s.pixels((0, 0, DIM), (80, 0, FOCUS), (240, 0, BG))
            s.client(95)
            s.pixels((4, 4, 63), (84, 4, 95), (244, 4, 31))
            s.client(127)
            s.pixels((4, 4, 95), (84, 4, 127), (244, 4, 63), (244, 124, 31))
            s.send("Super+Right", "Super+Down")
            s.pixels((240, 120, FOCUS))
            s.send("Super+Shift+Up")
            s.pixels((244, 4, 31), (240, 0, FOCUS))
            s.send("Super+Shift+Tab")
            s.pixels((84, 4, 127), (84, 124, 95), (4, 4, 31), (4, 124, 63), (244, 4, BG))
            s.send("Super+f", "Super+Tab")
            s.pixels((0, 0, 31), (319, 239, 31))
            events = s.finish()
            assert {"layout_next", "layout_previous"} <= {v for k, v in events if k == "action"}

    with session(config="") as s:
        path = Path(s.env["XDG_CONFIG_HOME"]) / "stilra/config"
        s.client(31)
        s.send("Super+Tab", "Super+2")
        s.client(63)
        replacement = """layout edge {
    columns = 1 1
    fill = right
    empty = keep
}
layout master-stack {
    columns = 1 1
    fill = left
    empty = keep
}
"""
        path.write_text(replacement)
        line(s.wm.stderr, b"^config ok$")
        s.pixels((0, 0, FOCUS), (160, 0, BG))
        s.send("Super+1")
        s.pixels((0, 0, BG), (160, 0, FOCUS))

        for _ in range(2):
            path.write_text(replacement)
            line(s.wm.stderr, b"^config ok$")

        events = s.finish()
        saves = [i for i, event in enumerate(events) if event == ["config", "ok"]]
        assert len(saves) == 3
        assert all(event[0] != "frame" for event in events[saves[-2] : saves[-1]])

    print(
        "weighted columns, empty columns, repeated and omitted columns, overflow and workspace layouts passed"
    )


def retile():
    """Retiled windows keep showing their last buffer until they commit the new size."""
    with session() as s:
        # Content rectangles of the left and right half tiles and the whole output.
        left, right, whole = (2, 2, 156, 236), (162, 2, 156, 236), (2, 2, 316, 236)

        def solid(frame, rect, color):
            assert frame.crop(*rect) == Frame.solid(*rect[2:], color), (rect, color)

        old = s.client(63)
        lazy = s.process([HELPER, "resize", "95", "lazy"], stderr=PIPE)
        line(lazy.stderr, rb"^committed 156x236$")
        line(lazy.stderr, b"entered")
        frame = s.frame((0, 0, FOCUS), (160, 0, DIM))
        solid(frame, left, 95)
        solid(frame, right, 63)

        # Closing the old window grows the new one before it has a matching buffer.
        s.send("Super+Right", "Super+d")
        assert old.wait() == 0
        line(lazy.stderr, rb"^deferred 316x236$")
        solid(s.frame((0, 0, FOCUS), (319, 239, FOCUS)), whole, 95)

        s.send("a")
        line(lazy.stderr, rb"^committed 316x236$")
        solid(s.frame((0, 0, FOCUS)), whole, 95)
        s.finish()

    # A new, smaller buffer that does not answer the grown tile is padded too.
    with session() as s:
        old = s.client(63)
        late = s.process([HELPER, "resize", "95", "late"], stderr=PIPE)
        line(late.stderr, rb"^committed 156x236$")
        line(late.stderr, b"entered")
        s.send("Super+Right", "Super+d")
        assert old.wait() == 0
        line(late.stderr, rb"^committed 140x236$")
        solid(s.frame((0, 0, FOCUS), (319, 239, FOCUS)), whole, 95)
        s.finish()

    print("retile without blank window frames passed")


def terminals():
    # Both foot processes append their client-side debug events to the env command's log.
    with session("--terminal", "env WAYLAND_DEBUG=1 foot -o cursor.blink=no cat") as s:
        terminal_log = s.app_log("env")

        for i in range(2):
            s.send("Super+Return")
            line(terminal_log, rb"wl_keyboard#\d+\.enter")

        s.pixels((0, 0, FOCUS), (160, 0, DIM))
        s.send("a", "b", "c")
        line(terminal_log, rb"wl_keyboard#\d+\.key\(\d+, \d+, 46, 1\)")
        s.send("Super+d")
        line(terminal_log, rb"xdg_toplevel#\d+\.close")
        line(terminal_log, rb"xdg_toplevel#\d+\.configure\(316, 236")
        s.pixels((160, 0, FOCUS))
        events = s.finish()
        assert sum(row[0] == "spawn" for row in events) == 2
        assert sum(row[0] == "map" for row in events) == 2
        assert {row[0] for row in events} >= {
            "key_in",
            "action",
            "spawn",
            "map",
            "focus",
            "frame",
        }

    print("two foot launches, tiling, typed keys, close and socket cleanup passed")
