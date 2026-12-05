"""Wayland client lifecycle, surface, selection and keyboard flows."""

import subprocess as sp
from pathlib import Path
from flow_session import BIN, HELPER, line, session
from layout_flow import BG


def reopen():
    with session() as s:
        p = s.process([HELPER, "95", "reopen"], stderr=sp.PIPE)
        line(p.stderr, b"entered")
        s.send("Escape")
        line(p.stderr, b"entered")
        s.pixels((16, 16, 95))
        s.finish()


def subsurface():
    with session() as s:
        p = s.process([HELPER, "95", "sub"], stderr=sp.PIPE)
        line(p.stderr, b"entered")
        s.send("Escape")
        line(p.stderr, b"cached")
        s.pixels((13, 13, 95))
        s.send("Escape")
        line(p.stderr, b"applied")
        s.pixels((13, 13, 200), (21, 13, 95))
        rgb = bytes([60, 40, 20])

        for name, base, left, right in [
            ("opaque", 255, 255, 255),
            ("translucent", 175, 175, 175),
            ("dot", 175, rgb, 175),
            ("moved", 175, 175, rgb),
            ("flat", 135, 135, 135),
        ]:
            s.send("Escape")
            line(p.stderr, f"alpha update {name}".encode())
            s.pixels((12, 13, base), (13, 13, left), (14, 13, right), (21, 13, 95))

        s.send("Escape")
        assert p.wait() != 0
        s.pixels((13, 13, BG))
        window = s.process([HELPER, "128", "alpha"], stderr=sp.PIPE)
        line(window.stderr, b"entered")
        over_background = bytes([138, 139, 142])
        frame = s.pixels(
            (2, 2, over_background), (2, 3, over_background), (3, 3, bytes([70, 51, 34]))
        )
        expected = bytearray()

        for x in range(316):
            a = x % 256

            for src, under in zip((255 - a, (5 * a) % 256, (3 * a) % 256), BG):
                expected.append(min(255, src + under * (255 - a) // 255))

        start = (4 * 320 + 2) * 3
        assert frame[start : start + len(expected)] == expected
        s.finish()


def popup():
    with session() as s:
        window = s.process([HELPER, "95", "popup"], stderr=sp.PIPE)
        line(window.stderr, b"entered")
        s.send("Escape")
        line(window.stderr, b"menu entered")
        s.pixels((13, 13, 95), (14, 14, 200), (22, 22, 95))
        s.send("a", "Escape")
        line(window.stderr, b"key 30")
        line(window.stderr, b"dismissed")
        s.pixels((14, 14, 95))
        s.finish()


def layer_popup():
    with session() as s:
        window = s.process([HELPER, "255", "popup"], stderr=sp.PIPE)
        line(window.stderr, b"entered")
        s.send("Escape")
        line(window.stderr, b"menu entered")
        s.pixels((152, 112, 200))
        s.send("a", "Escape")
        line(window.stderr, b"key 30")
        line(window.stderr, b"dismissed")
        s.pixels((152, 112, 255))
        s.finish()


def foreign_toplevel():
    with session() as s:
        window = s.client(95, "title", "panel-flow")
        observer = s.process([HELPER, "foreign-list"], stderr=sp.PIPE)
        line(observer.stderr, b"listed")
        s.send("Super+Shift+2")
        line(observer.stderr, b"activated")
        s.send("r")
        assert window.wait() == 0
        assert observer.wait() == 0
        s.finish()


def clipboard():
    with session() as s:
        source = s.client(95)
        s.send("c")
        line(source.stderr, b"selection")
        dest = s.process([HELPER, "50", "paste"], stderr=sp.PIPE)
        line(dest.stderr, b"selection")
        s.send("Escape")
        line(dest.stderr, b"pasted selected text")
        s.finish()


def global_keys():
    def events(client):
        # A focused sentinel orders both positive and negative observations.
        received = []
        mods = None

        for line in client.stderr:
            words = line.decode().split()

            if words == ["release", "44"]:
                return received

            if words[:1] == ["mods"]:
                mods = int(words[1])

            if words[:1] in (["key"], ["release"]) and words[1] != "44":
                received.append((words[0], int(words[1]), mods))

        raise AssertionError("client exited before sentinel")

    rules = """app *chat* {
 global-keys = Ctrl+F8
}
app example.* {
 global-keys = Ctrl+F8
}
app example.chat {
 exclusive-keys = Mod+F
}
app *chat {
 global-keys = Mod+D
}"""
    bindings = "keybinds {\n Mod+D = fullscreen\n Mod+Tab = none\n}\n"

    for enabled in (False, True):
        with session(config=bindings + (rules if enabled else "")) as s:
            chat = s.client(31, "listener", "example.chat")
            other = s.client(63, "listener", "unrelated")
            s.send("Super+2")
            focused = s.client(95, "listener", "editor")
            s.send("Super+Tab", "Super+D", "Super+F", "down:Ctrl+F8", "Super+1", "up:F8", "z")
            assert events(other) == ([] if enabled else [("release", 66, 0)])
            s.send("Super+2", "z")
            expected = [("key", 15, 64), ("release", 15, 64), ("key", 66, 4)]

            if enabled:
                expected.append(("release", 66, 0))

            assert events(focused) == expected
            # Move the nonmatching window away, leaving chat focused.
            s.send("Super+1", "Super+Shift+3", "Ctrl+F8", "z")
            expected = (
                [("key", 33, 64), ("release", 33, 64), ("key", 66, 4), ("release", 66, 0)]
                if enabled
                else []
            )
            assert events(chat) == expected + [("key", 66, 4), ("release", 66, 4)]
            trace = s.finish()
            assert ["action", "layout_next"] not in trace
            assert ["action", "close"] not in trace
            assert trace.count(["action", "fullscreen"]) == (1 if enabled else 2)
            assert trace.count(["pass", "1"]) == (4 if enabled else 0)

    with session(config="app chat {\n exclusive-keys = Ctrl+F8\n}") as s:
        target = s.client(31, "reopen", "chat")
        keyboard = s.process([BIN / "wm-bench", "stream"], stdin=sp.PIPE, stdout=sp.PIPE)
        line(keyboard.stdout, b"ready")

        def inject(*keys):
            keyboard.stdin.write(("\n".join(keys) + "\n").encode())
            keyboard.stdin.flush()

        inject("down:Ctrl+F8", "Escape")
        line(target.stderr, b"key 66")
        # Destroying the pressed window releases its keyboard before remapping.
        line(target.stderr, b"release 66")
        line(target.stderr, b"entered")
        inject("up:F8", "z")
        assert events(target) == []

        recipient = s.client(63, "listener", "chat")
        inject("down:Ctrl+F8")
        line(recipient.stderr, b"key 66")
        recipient.terminate()
        recipient.wait()
        line(target.stderr, b"entered")
        inject("up:F8", "z")
        assert events(target) == []
        s.finish()

    with session(config="") as s:
        chat = s.client(31, "listener", "chat")
        editor = s.client(63, "listener", "editor")
        path = Path(s.env["XDG_CONFIG_HOME"]) / "stilra/config"
        path.write_text("app chat {\n exclusive-keys = F8\n}")
        line(s.wm.stderr, b"^config ok$")
        keyboard = s.process([BIN / "wm-bench", "stream"], stdin=sp.PIPE, stdout=sp.PIPE)
        line(keyboard.stdout, b"ready")
        inject("down:F8", "down:t")
        line(chat.stderr, b"key 66")
        line(editor.stderr, b"key 20")
        path.write_text("keybinds {\n F8 = fullscreen\n}")
        line(s.wm.stderr, b"^config ok$")
        inject("Super+Right", "up:F8", "up:t")
        line(chat.stderr, b"release 66")
        line(editor.stderr, b"release 20")
        s.finish()

    print("binding overrides, pass recipients, paired releases and focus isolation passed")


def color_management():
    with session() as s:
        for mode in ("color-valid", "color-invalid", "color-valid"):
            assert s.process([HELPER, mode]).wait() == 0, mode

        events = [row for row in s.finish() if row[0] == "color"]
        assert len(events) == 10, events
        assert events[0][1] != events[5][1], events

        for group in (events[:5], events[5:]):
            surface = group[0][1]
            hdr = ["color", surface, "primaries=bt2020", "tf=pq", "max=10000"]
            sdr = ["color", surface, "primaries=srgb", "tf=gamma22", "max=203"]
            assert group == [hdr, sdr, hdr, sdr, hdr], group

    with session(
        "--hdr", "on", config="output {\n peak = 600\n min = 0.01\n reference-white = 150\n}\n"
    ) as s:
        assert s.process([HELPER, "color-hdr-output"]).wait() == 0
        s.finish()


def color_representation():
    with session() as s:
        for mode in ("valid", "invalid", "duplicate", "inert", "pixel-format", "valid"):
            assert s.process([HELPER, f"color-repr-{mode}"]).wait() == 0, mode

        events = [row for row in s.finish() if row[0] == "color-repr"]
        assert len(events) == 6, events
        assert len({row[1] for row in events}) == 4, events

        for parent, limited, reset in (events[:3], events[3:]):
            assert parent[1] != limited[1]
            assert limited[1] == reset[1]
            assert parent[2:] == ["alpha=straight", "coeffs=identity", "range=full"]
            assert limited[2:] == [
                "alpha=premultiplied-electrical",
                "coeffs=bt709",
                "range=limited",
            ]
            assert reset[2:] == ["alpha=premultiplied-electrical", "coeffs=identity", "range=full"]


def panel():
    with session() as s:
        monitor = s.process([HELPER, "panel"], stderr=sp.PIPE)
        events = monitor.stderr
        line(events, b"active 2")
        line(events, rb"sketch \[\] \[\] mode 1")
        window = s.client(95, "normal", "panel-test")
        line(events, rb'sketch \[\("panel-test", 1\)\] \[\] mode 0')
        s.send("Super+Shift+3")
        line(events, rb'sketch \[\] \[\("panel-test", 0\)\]')
        s.send("Super+3")
        line(events, b"active 3")
        line(events, rb'sketch \[\] \[\("panel-test", 1\)\]')
        window.terminate()
        window.wait()
        line(events, rb"sketch \[\] \[\]")
        s.send("Super+n", "Super+s")
        line(events, b"show 0")
        line(events, b"show 1")
        s.finish()
