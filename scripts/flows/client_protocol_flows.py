"""Client convenience protocol flows: cursor shape, activation, fractional scale, toplevel icons,
input methods."""

import struct
import subprocess as sp

from flow_session import BIN, HELPER, line, scratch, session
from input_devices import EV_KEY, KEY_A, devices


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

        return int(line(process.stdout, rb"^\d+$"))

    return send


def bench_resize_frames():
    """A still bench client reports each new buffer after wm paints it."""
    with session(env={"WM_BENCH_SIZE": "320x240", "WM_BENCH_CONTENT": "browser"}) as s:
        pointer = pointer_stream(s)
        client = s.process([BIN / "wm-bench", "surface", "resize-frames"], stdout=sp.PIPE)
        line(client.stdout, rb"^shown$")

        pointer("drag", "right", 160, 120)

        for x in (145, 130, 140):
            pointer("move", x, 120)
            line(client.stdout, rb"^shown$")

        pointer("button", "right", "up")
        s.finish()


def cursor_shape():
    with scratch() as icons:
        # The default theme inherits both the pointer and text from `base`.
        (icons / "Sunity-cursors").mkdir()
        (icons / "Sunity-cursors/index.theme").write_text("[Icon Theme]\nInherits=base\n")
        (icons / "base/cursors").mkdir(parents=True)
        cursor = xcursor([(16, 16, 16, 1, 1), (32, 32, 32, 3, 5)])
        (icons / "base/cursors/text").write_bytes(cursor)
        (icons / "base/cursors/left_ptr").write_bytes(xcursor([(32, 32, 32, 2, 4)]))
        env = {"XCURSOR_PATH": str(icons), "XCURSOR_THEME": "", "XCURSOR_SIZE": "30"}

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
        ["default", "size=32x32", "hotspot=2,4"],
    ], shapes


def pointer_constraint():
    with session() as s:
        client = s.process([HELPER, "proto-pointer-constraint"])
        assert client.wait() == 0
        s.finish()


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
        app_log = s.app_log(HELPER.name)
        line(app_log, rb"activation env wm-[0-9a-f]{16}-\d+")
        line(app_log, b"activation env done")
        events = [row[1:] for row in s.finish() if row[0] == "activation"]

    # A process the wm started may take focus with its inherited token.
    assert [state for _, state in events] == ["focus"], events

    with session("--refresh", "60", env={"WM_TEST_TIME_SCALE": "1000"}) as s:
        client = s.process([HELPER, "proto-activate-expired"])
        assert client.wait() == 0
        events = [row[2] for row in s.finish() if row[0] == "activation"]
        assert events == ["urgent"], events


def toplevel_icon():
    with session() as s:
        client = s.process([HELPER, "proto-icon"], stderr=sp.PIPE)
        line(client.stderr, rb"icon sizes \[32, 64\]")
        assert client.wait() == 0
        retired = s.process([HELPER, "proto-icon-retire"], stderr=sp.PIPE)
        assert retired.wait() == 0, retired.stderr.read()
        events = [row[1:] for row in s.finish() if row[0] == "toplevel-icon"]

    # Both explicit clearing and the death of a toplevel remove its icon.
    set_icon = ["name=utilities-terminal", "sizes=32"]
    cleared = ["name=-", "sizes=-"]
    assert [row[1:] for row in events] == [set_icon, cleared, set_icon, cleared], events
    assert events[0][0] == events[1][0] and events[2][0] == events[3][0], events


def input_method():
    with session() as s:
        method = s.process([HELPER, "proto-input-method"], stderr=sp.PIPE)
        line(method.stderr, b"ime ready")

        # One input method per seat: the second one is refused.
        second = s.process([HELPER, "proto-input-method-second"], stderr=sp.PIPE)
        line(second.stderr, b"ime unavailable")
        assert second.wait() == 0

        # The focused window's text input enables itself: the input method activates
        # with the text input's state and the popup sits below the cursor rectangle.
        field = s.process([HELPER, "proto-text-input"], stderr=sp.PIPE)
        line(field.stderr, b"ti enter")
        line(method.stderr, b"ime activate")
        line(method.stderr, b"ime surrounding abc 1 1")
        line(method.stderr, rb"ime content Value\(Email\)")
        line(method.stderr, b"ime done")
        line(method.stderr, b"ime popup 0 -12 5 12")

        # The input method answers with a preedit, then with a commit and a delete.
        line(field.stderr, rb"ti done serial=1 preedit=he@0-2 commit=- delete=0,0")
        line(field.stderr, rb"ti done serial=1 preedit=- commit=hello delete=1,0")

        # Keys go to the input method's grab, not to the focused client.
        s.send("a")
        line(method.stderr, b"ime key 30 pressed")
        line(method.stderr, b"ime key 30 released")

        # Another window takes focus: the text input leaves and the input method
        # deactivates.
        s.client(95)
        line(field.stderr, b"ti leave")
        line(method.stderr, b"ime deactivate")
        assert field.wait() == 0
        assert method.wait() == 0
        s.finish()


def input_method_disconnect():
    with session() as s:
        method = s.process([HELPER, "proto-input-method"], stderr=sp.PIPE)
        line(method.stderr, b"ime ready")
        field = s.process([HELPER, "proto-text-input"], stderr=sp.PIPE)
        line(field.stderr, rb"ti done serial=1 preedit=- commit=hello delete=1,0")

        method.kill()
        method.wait()

        replacement = s.process([HELPER, "proto-input-method"], stderr=sp.PIPE)
        status = line(replacement.stderr, rb"ime activate|ime unavailable")
        assert status.strip() == b"ime activate", status
        line(replacement.stderr, b"ime surrounding abc 1 1")
        line(replacement.stderr, b"ime popup 0 -12 5 12")
        s.send("a")
        line(replacement.stderr, b"ime key 30 pressed")
        line(replacement.stderr, b"ime key 30 released")
        s.finish()


def text_input_focus():
    with session() as s:
        client = s.process([HELPER, "proto-text-input-focus"], stderr=sp.PIPE)
        _, errors = client.communicate()
        assert client.returncode == 0, errors.decode()
        s.finish()


def toplevel_drag():
    drag_window(False)
    drag_window(True)


def touch_popup():
    with devices("", ("touchscreen", "touchscreen"), window=False) as (s, _, fakes):
        other = s.client(40)
        client = s.process([HELPER, "95", "touch-popup"], stderr=sp.PIPE)
        line(client.stderr, b"entered")
        pointer = pointer_stream(s)
        s.frame((80, 120, 95), (240, 120, 40))
        touch = fakes["touchscreen"]
        touch.down(1000, (0, 125, 167))
        touch.up(2000, 0)
        line(client.stderr, b"menu entered")
        s.frame((14, 14, 200))
        pointer("move", 240, 120)
        s.send("z")
        line(client.stderr, rb"key 44")
        touch.down(3000, (0, 125, 167))
        line(client.stderr, b"dismissed")
        touch.up(4000, 0)
        s.frame((14, 14, 95))
        pointer("move", 242, 120)
        s.send("z")
        line(other.stderr, rb"key 44")
        s.finish()


def non_pointer_drag():
    for mode, kind in (("keyboard", "keyboard"), ("touch", "touchscreen")):
        with devices("animations = off\n", (kind, kind), window=False) as (s, _, fakes):
            pointer = pointer_stream(s)
            client = s.process([HELPER, "proto-toplevel-drag", mode], stdin=sp.PIPE, stderr=sp.PIPE)
            line(client.stderr, b"^drag ready$")
            device = fakes[kind]
            pointer("move", 40, 40)

            if mode == "keyboard":
                device.send(1000, (EV_KEY, KEY_A, 1))
            else:
                device.down(1000, (0, 125, 167))

            line(client.stderr, b"^drag enter$")
            line(client.stderr, b"^drag mapped$")

            if mode == "keyboard":
                pointer("move", 170, 100)
            else:
                device.move(2000, (0, 532, 417))

            line(client.stderr, b"^drag motion$")
            s.frame((181, 111, 224))

            if mode == "keyboard":
                device.send(3000, (EV_KEY, KEY_A, 0))
            else:
                device.up(3000, 0)

            line(client.stderr, b"^drag dropped$")
            s.frame((181, 111, 144))
            client.stdin.close()
            assert client.wait() == 0
            s.finish()


def drag_window(dock, size="320x240"):
    env = {"WM_BENCH_COMPOSE": "1", "WM_BENCH_SIZE": size} if size != "320x240" else None

    with session("--size", size, config="animations = off\n", env=env) as s:
        pointer = pointer_stream(s)
        client = s.process(
            [HELPER, "proto-toplevel-drag", "dock" if dock else "detach"],
            stdin=sp.PIPE,
            stderr=sp.PIPE,
        )
        line(client.stderr, b"^drag ready$")
        pointer("move", 40, 40)
        pointer("button", "left", "down")
        line(client.stderr, b"^drag enter$")
        line(client.stderr, b"^drag mapped$")
        first_motion = pointer("move", 170, 100)
        s.frame((180, 110, 224), (191, 111, 224), (192, 111, 144))
        pointer("move", 220, 140)
        s.frame((230, 150, 224))
        drop = pointer("button", "left", "up")

        if dock:
            line(client.stderr, b"^drag docked$")

        line(client.stderr, b"^drag dropped$")
        pointer("move", 80, 80)
        s.frame((230, 150, 144))
        client.stdin.close()
        assert client.wait() == 0
        s.finish()
        trace = (s.path / "trace").read_text().splitlines() if env else []
        return [
            int(value)
            for timestamp, _, value in (row.split() for row in trace if " compose-ns " in row)
            if first_motion <= int(timestamp) < drop
        ]


def named_flows():
    """Client protocol flows by name, for the session-smoke runner."""
    return {
        "input-method": input_method,
        "input-method-disconnect": input_method_disconnect,
        "text-input-focus": text_input_focus,
        "cursor-shape": cursor_shape,
        "pointer-constraint": pointer_constraint,
        "activation": activation,
        "toplevel-icon": toplevel_icon,
    }
