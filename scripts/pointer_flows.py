"""Pointer delivery, floating geometry and nested pointer flows."""

import os
import signal
import subprocess as sp


def floating(session, line, BIN, BG, FOCUS):
    def pointer_stream(s):
        process = s.process([BIN / "wm-bench", "pointer"], stdin=sp.PIPE, stdout=sp.PIPE)
        line(process.stdout, rb"^ready$")

        def send(*args):
            process.stdin.write((" ".join(map(str, args)) + "\n").encode())
            process.stdin.flush()
            line(process.stdout, rb"^\d+$")

        return send

    with session(config="app tool* {\n floating = yes\n}") as s:
        pointer = pointer_stream(s)
        s.client(31)
        b = s.client(63, "fullscreen-float")
        s.send("Super+t")
        s.pixels((119, 89, FOCUS), (160, 120, 63), (20, 20, 31))
        s.send("Super+t")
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
        s.pixels((0, 0, 63))
        s.send("2")
        line(b.stderr, rb"^configure 80x60 fullscreen=false$")
        assert s.pixels() == floated
        pointer("drag", "right", 238, 177)
        pointer("move", 319, 239)
        pointer("button", "right", "up")
        s.pixels((285, 210, FOCUS))
        pointer("drag", "right", 284, 208)
        pointer("move", 170, 130)
        pointer("button", "right", "up")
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
        pointer = pointer_stream(s)
        client = s.client(31, "title")
        pointer("move", 80, 60)
        pointer("button", "left", "down")
        line(client.stderr, rb"^title drag applied$")
        pointer("move", 100, 80)
        pointer("button", "left", "up")
        s.pixels((100, 80, 31), (10, 10, BG))
        s.send("1")
        line(client.stderr, rb"^maximize applied$")
        s.pixels((0, 0, FOCUS))
        s.send("2")
        line(client.stderr, rb"^unmaximize applied$")
        s.pixels((100, 80, 31), (0, 0, BG))
        pointer("move", 138, 108)
        pointer("button", "right", "down")
        line(client.stderr, rb"^title drag applied$")
        pointer("move", 157, 127)
        pointer("button", "right", "up")
        s.pixels((159, 125, FOCUS))
        trace = s.finish()
        assert [e[1] for e in trace if e[0] == "float"] == ["1:1", "1:0", "1:1"]

    with session(config="app tool {\n floating = yes\n}") as s:
        pointer = pointer_stream(s)
        slow = s.client(63, "float", "tool")
        os.kill(slow.pid, signal.SIGSTOP)
        os.waitid(os.P_PID, slow.pid, os.WSTOPPED)
        pointer("drag", "right", 121, 91)
        pointer("move", 111, 81)
        # The stopped client owes the new size: its last buffer pads the grown tile.
        s.pixels((108, 78, FOCUS), (112, 82, 63), (120, 90, 63), (199, 149, 63))
        pointer("move", 101, 71)
        s.pixels((98, 68, FOCUS), (103, 73, 63), (120, 90, 63), (199, 149, 63))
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


def nested(session, line, BIN, HELPER, BG):
    with session() as host:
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
        with session() as host:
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
