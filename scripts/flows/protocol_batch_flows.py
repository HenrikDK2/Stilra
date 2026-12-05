"""Flows for small compositor protocols: decoration, buffers, hints, dialogs, timing."""

import subprocess as sp

from client_protocol_flows import pointer_stream
from flow_session import HELPER, line, session
from layout_flow import BG


def decoration():
    with session() as s:
        client = s.process([HELPER, "proto-decoration"], stderr=sp.PIPE)

        # The first configure, then one answer each to `set_mode` and `unset_mode`.
        for _ in range(3):
            line(client.stderr, b"decoration Value\\(ServerSide\\)")

        line(client.stderr, b"decoration Value\\(ServerSide\\)")
        line(client.stderr, b"decoration error")
        assert client.wait() == 0
        s.finish()


def single_pixel():
    with session() as s:
        client = s.process([HELPER, "single-pixel"], stdin=sp.PIPE, stderr=sp.PIPE)

        def color(r, g, b, a):
            client.stdin.write(f"color {r} {g} {b} {a}\n".encode())
            client.stdin.flush()
            line(client.stderr, b"solid applied")

        def shown():
            return s.frame()

        # An opaque pixel fills exactly the viewport destination, 100x100 at (110, 70).
        color(90 << 24, 90 << 24, 90 << 24, 255 << 24)
        frame = shown()

        for x, y in [(110, 70), (209, 70), (110, 169), (209, 169), (160, 120)]:
            assert frame.pixel(x, y) == (90, 90, 90), (x, y, frame.pixel(x, y))

        for x, y in [(109, 70), (210, 70), (110, 69), (110, 170)]:
            assert frame.pixel(x, y) == tuple(BG), (x, y, frame.pixel(x, y))

        # Premultiplied half alpha: the channels add the background's remainder.
        color(64 << 24, 0, 32 << 24, 128 << 24)
        pixel = shown().pixel(160, 120)

        for got, source, under in zip(pixel, (64, 0, 32), BG):
            assert abs(got - (source + under * 127 // 255)) <= 2, pixel

        # Fully transparent leaves the background.
        color(0, 0, 0, 0)
        assert shown().pixel(160, 120) == tuple(BG)

        # The client exits when its input closes; its surface leaves with it.
        client.stdin.close()
        assert client.wait() == 0
        s.finish()


def alpha_modifier():
    with session() as s:
        client = s.process([HELPER, "single-pixel"], stdin=sp.PIPE, stderr=sp.PIPE)

        def send(command):
            client.stdin.write(f"{command}\n".encode())
            client.stdin.flush()
            line(client.stderr, b"solid applied")

        def assert_mix(percent):
            pixel = s.frame().pixel(160, 120)

            for got, under in zip(pixel, BG):
                expected = (90 * percent + under * (100 - percent)) / 100
                assert abs(got - expected) <= 2, (percent, pixel)

        send(f"color {90 << 24} {90 << 24} {90 << 24} {255 << 24}")
        assert_mix(100)

        # The factor takes effect on the commit, as a share of full opacity.
        send(f"alpha {1 << 31}")
        assert_mix(50)
        send(f"alpha {(1 << 32) // 4}")
        assert_mix(25)
        send("alpha 0")
        assert_mix(0)

        # Removing the modifier restores the surface at the next commit.
        send("alpha-destroy")
        assert_mix(100)

        client.stdin.close()
        assert client.wait() == 0
        s.finish()


def content_type():
    for kind, config, expected in (
        ("game", None, ["vsync", "async", "vsync"]),
        ("game", "allow-tearing = off\n", ["vsync"]),
        ("video", None, ["vsync"]),
        ("photo", None, ["vsync"]),
    ):
        with session(config=config) as s:
            client = s.process([HELPER, "95", "fullscreen-initial", kind], stderr=sp.PIPE)
            line(client.stderr, b"entered")
            assert s.pixels() == bytes([95]) * (320 * 240 * 3)
            s.send("2")
            line(client.stderr, rb"fullscreen=false")
            s.pixels()
            events = s.finish()

            # The hint is stored per surface; only `game` may flip async without tearing control.
            assert [row[2] for row in events if row[0] == "content-type"] == [kind], events
            assert [row[1] for row in events if row[0] == "flip"] == expected, events


def dialog():
    with session() as s:
        pointer = pointer_stream(s)
        client = s.process([HELPER, "proto-dialog"], stdin=sp.PIPE, stderr=sp.PIPE)

        def settled():
            """Client output up to the next `dialog ready|applied` line."""
            lines = []

            for raw in client.stderr:
                lines.append(raw.decode().strip())

                if lines[-1].startswith("dialog "):
                    return lines

            raise AssertionError("client ended")

        def command(text):
            client.stdin.write(f"{text}\n".encode())
            client.stdin.flush()

            return settled()

        # The dialog maps last and takes the keyboard.
        assert settled()[-1] == "dialog ready focus=child"

        # Modal: the pointer passes over the parent's surface; focus stays on the dialog.
        pointer("move", 30, 30)
        seen = command("sync")
        assert seen == ["dialog applied focus=child"], seen

        # Not modal: the parent takes pointer focus and the keyboard again.
        assert command("unmodal")[-1] == "dialog applied focus=child"
        pointer("move", 32, 32)
        seen = command("sync")
        assert seen[-1] == "dialog applied focus=parent", seen
        assert any(row.startswith("pointer enter") for row in seen), seen

        # Modal again: the keyboard returns to the dialog at once.
        assert command("modal")[-1] == "dialog applied focus=child"
        pointer("move", 34, 34)
        seen = command("sync")
        assert not any(row.startswith("pointer enter") for row in seen), seen
        assert seen[-1] == "dialog applied focus=child", seen

        # One dialog object per toplevel.
        client.stdin.write(b"duplicate\n")
        client.stdin.flush()
        line(client.stderr, b"dialog error")
        assert client.wait() == 0
        s.finish()


def system_bell():
    # The configured command starts on a ring; each ring is traced.
    with session(config=f"bell = {HELPER} bell-hook\n") as s:
        client = s.process([HELPER, "proto-bell"], stderr=sp.PIPE)
        line(client.stderr, b"bell rung")
        line(s.wm.stderr, b"bell hook")
        assert client.wait() == 0
        rings = [row[1:] for row in s.finish() if row[0] == "bell"]

    surface = rings[0][0]
    assert surface.startswith("surface=") and surface != "surface=-", rings
    assert rings == [[surface], ["surface=-"], [surface]], rings

    # Without a command a ring is only traced.
    with session() as s:
        client = s.process([HELPER, "proto-bell"], stderr=sp.PIPE)
        line(client.stderr, b"bell rung")
        assert client.wait() == 0
        assert len([row for row in s.finish() if row[0] == "bell"]) == 3


def toplevel_tag():
    rule = "app tag:glass {\n opacity = 50%\n}\n"

    # A window tagged `glass` gets the rule, whatever its app id.
    with session(config=rule) as s:
        s.client(96, "--tag", "glass")
        frame = s.frame()

        for got, under in zip(frame.pixel(8, 8), BG):
            assert abs(got - (96 + under) / 2) <= 1, frame.pixel(8, 8)

        s.finish()

    # The app id `glass` is not the tag `glass`.
    with session(config=rule) as s:
        s.client(96, "--app-id", "glass")
        s.frame((8, 8, 96))
        s.finish()


def named_flows():
    """Protocol batch flows by name, for the session-smoke runner."""
    return {
        "decoration": decoration,
        "single-pixel": single_pixel,
        "alpha-modifier": alpha_modifier,
        "content-type": content_type,
        "dialog": dialog,
        "system-bell": system_bell,
        "toplevel-tag": toplevel_tag,
    }
