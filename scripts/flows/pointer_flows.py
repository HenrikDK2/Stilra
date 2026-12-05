"""Pointer delivery, floating geometry and nested pointer flows."""

import os
import signal
import subprocess as sp

from frame_pixels import Frame


def pointer_stream(s, line, BIN):
    """A `send(*args)` that drives `wm-bench pointer` in session `s`."""
    process = s.process([BIN / "wm-bench", "pointer"], stdin=sp.PIPE, stdout=sp.PIPE)
    line(process.stdout, rb"^ready$")

    def send(*args):
        process.stdin.write((" ".join(map(str, args)) + "\n").encode())
        process.stdin.flush()
        line(process.stdout, rb"^\d+$")

    return send


def tile_drag(session, line, BIN, BG, FOCUS):
    floating = "app test-float {\n floating = yes\n}\n"

    with session(config=floating) as s:
        pointer = pointer_stream(s, line, BIN)
        s.client(31)
        client = s.client(63, "float", "test-float")
        pointer("drag", "left", 160, 120)
        pointer("move", 80, 120)
        pointer("key", 42, "down")
        s.frame((80, 0, FOCUS), (80, 120, 63), (0, 0, (54, 62, 68)))
        pointer("key", 42, "up")
        s.frame((80, 0, FOCUS))
        pointer("move", 240, 120)
        s.frame((80, 0, (54, 62, 68)), (240, 0, FOCUS))

        pointer("key", 42, "down")
        pointer("key", 42, "up")
        s.frame((240, 0, (54, 62, 68)))
        pointer("button", "left", "up")
        s.frame((240, 120, 63), (80, 120, 31))

        pointer("drag", "left", 240, 120)
        pointer("key", 54, "down")
        pointer("key", 54, "up")
        s.frame((240, 0, FOCUS))
        pointer("key", 1, "down")
        pointer("key", 1, "up")
        s.frame((240, 0, (54, 62, 68)))
        pointer("button", "left", "up")

        pointer("drag", "left", 240, 120)
        pointer("key", 42, "down")
        pointer("key", 42, "up")
        s.frame((240, 0, FOCUS))
        pointer("button", "left", "up")
        line(client.stderr, rb"^resized$")
        s.frame((240, 40, 63), (80, 40, 31))
        drops = [event[2:] for event in s.finish() if event[0] == "tile-drop"]

    assert drops == [["160", "0", "160", "240"]], drops

    print("tile drag preview, toggle, Escape and drop passed")


def tile_drag_output(session, line, BIN, BG, FOCUS):
    config = """
app test-float {
    floating = yes
}
window {
    tile-drag-key = F8
}
layout centered {
    columns = 25% 50% 25%
    fill = middle, left, right
    extra = right
    empty = keep
}
"""

    # The pointer driver maps a 320x240 extent onto the 640x240 canvas.
    with session("--outputs", "2", config=config, env={"WM_BENCH_SIZE": "320x240"}) as s:
        pointer = pointer_stream(s, line, BIN)
        client = s.client(63, "float", "test-float")
        pointer("drag", "left", 160, 120)
        pointer("move", 240, 120)
        s.frame((480, 0, BG))
        pointer("key", 66, "down")
        pointer("key", 66, "up")
        s.frame((480, 0, FOCUS), (320, 0, BG))
        pointer("button", "left", "up")
        line(client.stderr, rb"^resized$")
        s.frame((320, 0, FOCUS), (160, 40, BG))

        pointer("move", 160, 120)
        s.client(95, "float", "test-float")
        pointer("drag", "left", 160, 120)
        pointer("key", 66, "down")
        pointer("key", 66, "up")
        pointer("move", 270, 120)
        s.frame((480, 0, FOCUS))
        pointer("move", 210, 120)
        s.frame((360, 0, FOCUS))
        pointer("button", "left", "up")
        drops = [event[2:] for event in s.finish() if event[0] == "tile-drop"]

    assert drops == [["320", "0", "320", "240"], ["320", "0", "80", "240"]], drops
    print("tile drag custom key and cross-output placement passed")


def float_border(session, line, BIN, HELPER, BG, FOCUS):
    """The border hugs the size a floating client commits, not the size wm asked for."""

    def window(frame, width, height):
        # The window starts centered, its 80x64 content at (120, 88), and grows
        # to the bottom right.
        content = frame.crop(120, 88, width, height)
        assert content == Frame.solid(width, height, 127), (width, height)
        right, bottom = 120 + width, 88 + height

        for x, y, color in [
            (right, 88, FOCUS),
            (right + 1, bottom + 1, FOCUS),
            (right + 2, 88, BG),
            (120, bottom, FOCUS),
            (120, bottom + 2, BG),
        ]:
            assert frame.pixel(x, y) == tuple(color), (x, y, frame.pixel(x, y), color)

    with session(config="app resize {\n floating = yes\n}") as s:
        pointer = pointer_stream(s, line, BIN)
        client = s.process([HELPER, "resize", "127", "step"], stderr=sp.PIPE)
        line(client.stderr, rb"^committed 80x64$")
        line(client.stderr, b"entered")
        window(s.frame(), 80, 64)

        # Asked for 117x93, the client answers in 16 px cells.
        pointer("drag", "right", 198, 150)
        pointer("move", 235, 179)
        line(client.stderr, rb"^configure 117x93$")
        line(client.stderr, rb"^committed 112x80$")
        window(s.frame(), 112, 80)

        # The drag clamps to the client's 200x150 maximum.
        pointer("move", 319, 239)
        line(client.stderr, rb"^configure 200x150$")
        line(client.stderr, rb"^committed 192x144$")
        pointer("button", "right", "up")
        window(s.frame(), 192, 144)
        s.finish()

    print("floating border hugs committed size, drag clamps to max passed")


def floating(session, line, BIN, BG, FOCUS):
    with session(config="app tool* {\n floating = yes\n}") as s:
        pointer = pointer_stream(s, line, BIN)
        s.client(31)
        b = s.client(63, "fullscreen-float")
        s.send("Super+t")
        line(b.stderr, rb"^resized$")
        s.pixels((119, 89, FOCUS), (160, 120, 63), (20, 20, 31))
        s.send("Super+t")
        line(b.stderr, rb"^resized$")
        s.pixels((20, 20, 63), (200, 20, 31))
        pointer("drag", "left", 0, 40)
        pointer("move", 30, 70)
        pointer("button", "left", "up")
        s.pixels((190, 150, 63), (140, 110, 31))
        s.send("z")

        while (event := b.stderr.readline()).strip() != b"key 44":
            assert event and not event.startswith(b"button"), event

        s.send("Super+Left")
        s.pixels((0, 0, FOCUS))
        s.send("Super+Right")
        s.pixels((148, 118, FOCUS))
        s.send("Super+Shift+Right")
        s.pixels((205, 150, 63), (155, 150, 31))
        s.send("Super+Shift+2", "Super+2")
        s.pixels((205, 150, 63), (155, 150, BG))
        floated = s.pixels()
        s.send("1")
        line(b.stderr, rb"^configure 320x240 fullscreen=true$")
        line(b.stderr, rb"^resized$")
        s.pixels((0, 0, 63))
        s.send("2")
        line(b.stderr, rb"^configure 80x60 fullscreen=false$")
        line(b.stderr, rb"^resized$")
        assert s.pixels() == floated
        pointer("drag", "right", 238, 177)
        pointer("move", 319, 239)
        pointer("button", "right", "up")
        line(b.stderr, rb"^resized$")
        s.pixels((285, 210, FOCUS))
        pointer("drag", "right", 284, 208)
        pointer("move", 170, 130)
        pointer("button", "right", "up")
        line(b.stderr, rb"^resized$")
        s.pixels((207, 150, FOCUS))
        s.send(*(["Super+Shift+Right"] * 12))
        s.pixels((288, 145, FOCUS), (290, 145, 63))
        s.send("Super+1")
        s.client(95, "fixed")
        s.pixels((160, 120, 95), (20, 20, 31))
        s.client(127, "float", "toolbox")
        s.pixels((160, 120, 127), (20, 20, 31))
        s.send("Super+Shift+Right")
        pointer("move", 123, 120)
        pointer("button", "left", "down")
        pointer("button", "left", "up")
        s.pixels((160, 120, 95))
        trace = s.finish()
        assert sum(event == ["float", "2:1"] for event in trace) == 2 and ["float", "2:0"] in trace

    with session() as s:
        pointer = pointer_stream(s, line, BIN)
        client = s.client(31, "title")
        pointer("move", 80, 60)
        pointer("button", "left", "down")
        line(client.stderr, rb"^title drag applied$")
        pointer("move", 100, 80)
        pointer("button", "left", "up")
        s.pixels((100, 80, 31), (10, 10, BG))
        s.send("1")
        line(client.stderr, rb"^maximize applied$")
        line(client.stderr, rb"^resized$")
        s.pixels((0, 0, FOCUS))
        s.send("2")
        line(client.stderr, rb"^unmaximize applied$")
        line(client.stderr, rb"^resized$")
        s.pixels((100, 80, 31), (0, 0, BG))
        pointer("move", 138, 108)
        pointer("button", "right", "down")
        line(client.stderr, rb"^title drag applied$")
        pointer("move", 157, 127)
        pointer("button", "right", "up")
        line(client.stderr, rb"^resized$")
        s.pixels((159, 125, FOCUS))
        trace = s.finish()
        assert [e[1] for e in trace if e[0] == "float"] == ["1:1", "1:0", "1:1"]

    with session(config="app tool {\n floating = yes\n}") as s:
        pointer = pointer_stream(s, line, BIN)
        slow = s.client(63, "float", "tool")
        os.kill(slow.pid, signal.SIGSTOP)
        os.waitid(os.P_PID, slow.pid, os.WSTOPPED)
        pointer("drag", "right", 121, 91)
        pointer("move", 111, 81)
        # The stopped client has not answered: the border keeps hugging its buffer.
        hugging = (119, 89, FOCUS), (201, 151, FOCUS), (120, 90, 63), (199, 149, 63)
        s.pixels((108, 78, BG), (112, 82, BG), *hugging)
        pointer("move", 101, 71)
        s.pixels((98, 68, BG), (103, 73, BG), *hugging)
        pointer("button", "right", "up")
        os.kill(slow.pid, signal.SIGCONT)
        s.finish()

    with session() as s:
        s.client(31)
        dialog = s.client(95, "dialog")
        s.send("Escape")
        line(dialog.stderr, b"entered")
        s.pixels((58, 103, FOCUS), (60, 110, 95), (20, 20, 95), (200, 20, 31))
        trace = s.finish()
        assert ["float", "3:1"] in trace


# `--size` only sets the initial size: the host floats the nested window so it keeps it.
NESTED_FLOAT = "app wm {\n floating = yes\n}\n"


def nested(session, line, BIN, HELPER, BG):
    with session(config=NESTED_FLOAT) as host:
        child = host.process(
            [
                BIN / "wm",
                "--backend",
                "nested",
                "--mod",
                "alt",
                "--socket",
                "inner",
                "--size",
                "200x120",
                "--trace",
                host.path / "nested.trace",
            ],
            stdout=sp.PIPE,
        )
        assert child.stdout.readline() == b"inner\n"
        window = host.process(["env", "WAYLAND_DISPLAY=inner", HELPER, "95"], stderr=sp.PIPE)
        line(window.stderr, b"frame done")
        host.pixels((16, 16, BG), (76, 76, 95))
        injector = host.process([HELPER, "0", "pointer"], stderr=sp.PIPE)
        assert injector.wait() == 0
        line(window.stderr, b"motion 16 16")
        line(window.stderr, b"button 272")
        host.send("a")
        line(window.stderr, b"key 30")
        host.send("Alt+Shift+E")
        assert child.wait() == 0
        assert " present " in (host.path / "nested.trace").read_text()
        host.finish()

    for pool in ("sealed-pool", "plain-pool"):
        with session(config=NESTED_FLOAT) as host:
            child = host.process(
                [
                    BIN / "wm",
                    "--backend",
                    "nested",
                    "--mod",
                    "alt",
                    "--socket",
                    "inner",
                    "--size",
                    "320x240",
                    "--trace",
                    host.path / "nested.trace",
                ],
                stdout=sp.PIPE,
            )
            assert child.stdout.readline() == b"inner\n"
            window = host.process(
                [
                    "env",
                    "WAYLAND_DISPLAY=inner",
                    HELPER,
                    "95",
                    "fullscreen-initial",
                    pool,
                ],
                stderr=sp.PIPE,
            )
            line(window.stderr, b"frame done")
            host.pixels((160, 120, 95))
            host.send("Alt+Shift+E")
            assert child.wait() == 0
            direct = "present path=direct" in (host.path / "nested.trace").read_text()
            assert direct == (pool == "sealed-pool"), pool
            host.finish()
