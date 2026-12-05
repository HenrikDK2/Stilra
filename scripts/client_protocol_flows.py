"""Client convenience protocol flows: cursor shape, activation, fractional scale, toplevel icons."""

import struct
import subprocess as sp

from flow_session import BIN, HELPER, line, scratch, session


def xcursor(images):
    """An Xcursor file holding `(nominal, width, height, x_hot, y_hot)` images of opaque white."""
    header = struct.pack("<4sIII", b"Xcur", 16, 0x10000, len(images))
    position = 16 + 12 * len(images)
    toc, chunks = b"", b""

    for nominal, width, height, x_hot, y_hot in images:
        toc += struct.pack("<III", 0xFFFD0002, nominal, position + len(chunks))
        chunk = struct.pack("<9I", 36, 0xFFFD0002, nominal, 1, width, height, x_hot, y_hot, 0)
        chunks += chunk + b"\xff" * (width * height * 4)

    return header + toc + chunks


def pointer_stream(s):
    process = s.process([BIN / "wm-bench", "pointer"], stdin=sp.PIPE, stdout=sp.PIPE)
    line(process.stdout, rb"^ready$")

    def send(*args):
        process.stdin.write((" ".join(map(str, args)) + "\n").encode())
        process.stdin.flush()
        line(process.stdout, rb"^\d+$")

    return send


def cursor_shape():
    with scratch() as icons:
        # `test` has no cursors of its own and inherits `text` from `base`.
        (icons / "test").mkdir()
        (icons / "test/index.theme").write_text("[Icon Theme]\nInherits=base\n")
        (icons / "base/cursors").mkdir(parents=True)
        cursor = xcursor([(16, 16, 16, 1, 1), (32, 32, 32, 3, 5)])
        (icons / "base/cursors/text").write_bytes(cursor)
        env = {"XCURSOR_PATH": str(icons), "XCURSOR_THEME": "test", "XCURSOR_SIZE": "30"}

        with session(env=env) as s:
            pointer = pointer_stream(s)
            client = s.process([HELPER, "proto-cursor"], stderr=sp.PIPE)
            line(client.stderr, b"cursor ready")
            pointer("move", 160, 120)
            line(client.stderr, b"cursor shaped")
            assert client.wait() == 0
            shapes = [row[1:] for row in s.finish() if row[0] == "cursor-shape"]

    # The shape asked for before pointer focus is ignored; `wait` is not in the
    # theme and falls back to the built-in arrow; the client's exit resets the shape.
    assert shapes == [
        ["text", "size=32x32", "hotspot=3,5"],
        ["wait", "size=10x20", "hotspot=0,0"],
        ["default", "size=10x20", "hotspot=0,0"],
    ], shapes


def activation():
    with session() as s:
        client = s.process([HELPER, "proto-activate"], stderr=sp.PIPE)
        line(client.stderr, b"activated")
        line(client.stderr, b"urgent")
        assert client.wait() == 0
        events = [row[1:] for row in s.finish() if row[0] == "activation"]

    # The valid token focuses `first`; the invalid and the reused token mark `second` urgent.
    first, second = events[0][0], events[1][0]
    assert first != second, events
    assert events == [[first, "focus"], [second, "urgent"], [second, "urgent"]], events

    config = f"keybinds {{\n Super+y = spawn {HELPER} proto-activate-env\n}}\n"

    with session(config=config) as s:
        s.send("Super+y")
        line(s.wm.stderr, rb"activation env wm-[0-9a-f]{16}-\d+")
        line(s.wm.stderr, b"activation env done")
        events = [row[1:] for row in s.finish() if row[0] == "activation"]

    # A process the wm started may take focus with its inherited token.
    assert [state for _, state in events] == ["focus"], events


def toplevel_icon():
    with session() as s:
        client = s.process([HELPER, "proto-icon"], stderr=sp.PIPE)
        line(client.stderr, rb"icon sizes \[32, 64\]")
        assert client.wait() == 0
        events = [row[2:] for row in s.finish() if row[0] == "toplevel-icon"]

    # Set, then removed; the rejected change after use leaves no record.
    assert events == [
        ["name=utilities-terminal", "sizes=32"],
        ["name=-", "sizes=-"],
    ], events


def named_flows():
    """Client protocol flows by name, for the session-smoke runner."""
    return {
        "cursor-shape": cursor_shape,
        "activation": activation,
        "toplevel-icon": toplevel_icon,
    }
