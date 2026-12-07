"""Use the real greeter with a private greetd conversation."""

import json
import os
import re
import shlex
import shutil
import socket
import struct
import subprocess
from contextlib import ExitStack, closing
from pathlib import Path

from frame_pixels import Frame
from input_devices import BTN_LEFT, EV_ABS, EV_KEY, Fake
from session_io import log_lines, recorded_frames
from visuals import deadline


def exchange(peer, stream, kind, reply):
    (size,) = struct.unpack("=I", stream.read(4))
    message = json.loads(stream.read(size))
    assert message["type"] == kind, message["type"]
    payload = json.dumps(reply).encode()
    peer.sendall(struct.pack("=I", len(payload)) + payload)

    return message


def child(stack, argv, env, *, stderr=None):
    process = subprocess.Popen(argv, env=env, stdout=subprocess.PIPE, stderr=stderr)

    def stop():
        if process.poll() is None:
            process.terminate()

        process.wait(timeout=10)

    stack.callback(stop)

    return process


def greeter(stack, env, renderer, child, *, size="800x600", program=None):
    process = child(
        stack,
        [
            "wm",
            "--backend",
            "headless",
            "--socket",
            "journey-greeter",
            "--size",
            size,
            "--renderer",
            renderer,
            "--greeter",
            program or shutil.which("stilra-greeter", path=env["PATH"]),
        ],
        env,
    )

    for line in process.stdout:
        if line.strip() == b"drawn":
            return process

    raise AssertionError(f"greeter exited {process.wait()}")


def keystrokes(fifo, *codes, seconds=3):
    with fifo.open("wb", buffering=0) as keyboard:
        for code in codes:
            for kind, key, value in ((1, code, 1), (1, code, 0), (0, 0, 0)):
                keyboard.write(struct.pack("<qqHHi", seconds, 0, kind, key, value))


def login_attempt(peer, stream, user, password, outcome):
    prompt = {"type": "auth_message", "auth_message_type": "secret", "auth_message": "Password:"}
    assert exchange(peer, stream, "create_session", prompt)["username"] == user
    response = exchange(peer, stream, "post_auth_message_response", outcome)
    assert response["response"] == password
    kind = "start_session" if outcome["type"] == "success" else "cancel_session"

    return exchange(peer, stream, kind, {"type": "success"})


def login(
    root,
    stack,
    env,
    renderer,
    *,
    size="800x600",
    observe=lambda _: None,
    session_env=None,
    stderr=None,
):
    server = stack.enter_context(socket.socket(socket.AF_UNIX))
    server.bind(env["GREETD_SOCK"])
    server.listen(1)
    observe("greeter exec")
    process = greeter(stack, env, renderer, child, size=size)
    observe("greeter frame")
    keystrokes(root / "keyboard", 45, seconds=1)  # x

    with (root / "keyboard").open("wb", buffering=0) as keyboard:
        for code, value in ((42, 1), (102, 1), (102, 0), (42, 0), (0, 0)):
            keyboard.write(struct.pack("<qqHHi", 1, 0, int(code != 0), code, value))

    keystrokes(root / "keyboard", 20, 18, 31, 20, 28, seconds=1)  # test, Enter

    with server.accept()[0] as peer, peer.makefile("rb") as stream:
        request = login_attempt(peer, stream, env["USER"], "test", {"type": "success"})

    observe("greetd start_session reply")
    assert process.wait() == 0
    command = shlex.split(" ".join(request["cmd"]))
    assert command == ["stilra-session"], command
    environment = env | (session_env or {}) | dict(item.split("=", 1) for item in request["env"])
    observe("session exec")

    return child(stack, command, environment, stderr=stderr)


def choose_session_with_pointer(desktop, mouse, frames, rows, keyboard):
    def move(x, y):
        absolute_x = round(x * 1000 / 800)
        absolute_y = round(y * 1000 / 600)
        mouse.send(3_000_000, (EV_ABS, 0, absolute_x), (EV_ABS, 1, absolute_y))

    def button(down):
        mouse.send(3_000_000, (EV_KEY, BTN_LEFT, int(down)))

    def crop(frame, x, y):
        return Frame.parse(frame).crop(x - 9, y - 6, 18, 12)

    def cursor(shape):
        pattern = rb"wp_cursor_shape_device_v1@\d+\.set_shape\(\d+, " + str(shape).encode() + rb"\)"
        next(row for row in rows if re.search(pattern, row))

    def click(x, y):
        move(x, y)
        button(True)
        button(False)

    def transition(point, trigger):
        with deadline(f"greeter transition at {point}"), closing(recorded_frames(frames)) as shots:
            before = crop(max(frames.glob("*.ppm")).read_bytes(), *point)
            trigger()
            next(shot for shot in shots if crop(shot, *point).max_difference(before) > 10)

    def feedback(x, y):
        with (
            deadline(f"greeter button feedback at {(x, y)}"),
            closing(recorded_frames(frames)) as shots,
        ):
            before = crop(max(frames.glob("*.ppm")).read_bytes(), x, y)
            move(x, y)
            cursor(4)
            hover = next(
                row for shot in shots if (row := crop(shot, x, y)).max_difference(before) > 3
            )
            button(True)
            next(shot for shot in shots if crop(shot, x, y).max_difference(hover) > 2)
            move(180, 445)
            cursor(1)
            next(shot for shot in shots if crop(shot, x, y).max_difference(before) <= 2)
            move(x, y)
            cursor(4)
            next(shot for shot in shots if crop(shot, x, y).max_difference(hover) <= 2)
            button(False)
            move(180, 445)
            cursor(1)
            next(shot for shot in shots if crop(shot, x, y).max_difference(before) <= 2)

    desktop.step("check greeter session, user and power button hover, press and cancellation")

    for x in (50, 400, 748, 776):
        feedback(x, 576)

    desktop.step("exercise account selection, manual account entry and disabled Continue")
    feedback(400, 281)
    transition((400, 300), lambda: click(400, 576))
    feedback(488, 218)
    feedback(400, 291)
    feedback(400, 380)
    transition((330, 220), lambda: click(400, 380))

    with deadline("greeter text cursor and disabled Continue"):
        move(400, 246)
        cursor(9)
        move(400, 380)
        cursor(1)

    transition((315, 246), lambda: keystrokes(keyboard, 20, 18, 31, 20))
    feedback(400, 380)
    transition((400, 300), lambda: click(488, 218))

    desktop.step("open the greeter session list and choose the first session by pointer")

    with deadline("greeter session list did not open"), closing(recorded_frames(frames)) as shots:
        before = crop(max(frames.glob("*.ppm")).read_bytes(), 50, 523)
        move(50, 576)
        button(True)
        button(False)
        next(shot for shot in shots if crop(shot, 50, 523).max_difference(before) > 10)

    for y in (501, 523, 545):
        feedback(50, y)

    with deadline("greeter session list did not close"), closing(recorded_frames(frames)) as shots:
        move(50, 523)
        button(True)
        button(False)
        next(shot for shot in shots if crop(shot, 50, 523).max_difference(before) <= 2)

    desktop.step("check the greeter password and submit by pointer")

    with deadline("greeter password text cursor"):
        move(400, 324)
        cursor(9)

    transition((310, 323), lambda: keystrokes(keyboard, 20, 18, 31, 20))
    feedback(492, 324)
    click(492, 324)


def greeter_choices(desktop):
    # This compositor reads its own virtual keyboard and has no public Wayland socket.
    root = desktop.home / "greeter-choices"
    root.mkdir()
    fifo = root / "keyboard"
    os.mkfifo(fifo)
    pointer = root / "pointer"
    os.mkfifo(pointer)
    frames = root / "frames"
    frames.mkdir()
    env = desktop.env | {
        "GREETD_SOCK": str(root / "greetd"),
        "STILRA_GREETER_USERS": f"{desktop.env['USER']} zeta1 zeta2 zeta3 zeta4 zeta5",
        "WM_TEST_EVDEV": f"keyboard:greeter:{fifo},absolute-mouse:greeter-pointer:{pointer}",
        "WM_TEST_ANIMATION_FRAMES": str(frames),
        "XDG_DATA_DIRS": ":".join(
            [str(root)]
            + [
                directory
                for directory in desktop.env["XDG_DATA_DIRS"].split(":")
                if not (Path(directory) / "wayland-sessions").is_dir()
            ]
        ),
    }
    sessions = root / "wayland-sessions"
    sessions.mkdir()

    for session, label, command in (
        ("a", "A different session", "touch " + str(root / "chosen")),
        ("b", "B remembered session", "false"),
    ):
        (sessions / f"{session}.desktop").write_text(
            f"[Desktop Entry]\nType=Application\nName={label}\nExec={command}\n"
        )

    user = env["USER"]
    program = root / "greeter-cursor"
    protocol = root / "cursor.log"
    binary = shutil.which("stilra-greeter", path=env["PATH"])
    program.write_text(
        f"#!/bin/sh\nexec env WAYLAND_DEBUG=client {shlex.quote(binary)} "
        f"2>{shlex.quote(str(protocol))}\n"
    )
    program.chmod(0o700)
    remembered = Path(env["XDG_STATE_HOME"]) / "stilra/greeter"
    original = remembered.read_bytes()
    remembered.write_text(f"{user}\n{user}\tb\n")

    try:
        with ExitStack() as stack:
            server = stack.enter_context(socket.socket(socket.AF_UNIX))
            server.bind(env["GREETD_SOCK"])
            server.listen(1)
            desktop.step(
                "show remembered session and reject wrong password",
                rules=(("auth", "greetd reply", "The private greetd rejected the wrong password"),),
            )
            process = greeter(stack, env, env["STILRA_HEADLESS_RENDERER"], child)
            log = remembered.parent / "logs/stilra-greeter.log"
            rows = log_lines(log, stack)
            next(row for row in rows if re.search(rb'remembered=Some\("b"\).*session="b"', row))

            with closing(recorded_frames(frames)) as screenshots:
                keystrokes(fifo, 48, 30, 32, 28)  # bad, Enter
                denied = {
                    "type": "error",
                    "error_type": "auth_error",
                    "description": "Wrong password",
                }
                peer = stack.enter_context(server.accept()[0])
                stream = stack.enter_context(peer.makefile("rb"))
                login_attempt(peer, stream, user, "bad", denied)
                next(row for row in rows if b"denied=true" in row)
                # The password error ring uses the greeter theme's danger color.
                next(
                    frame for frame in screenshots if b"\xff\x6b\x5e" * 8 in Frame.parse(frame).data
                )

            desktop.step("restart greeter with the existing keyboard node")
            process.terminate()
            process.wait(timeout=10)
            process = greeter(stack, env, env["STILRA_HEADLESS_RENDERER"], child, program=program)
            pointers = log_lines(protocol, stack)

            with closing(Fake(pointer)) as mouse:
                choose_session_with_pointer(desktop, mouse, frames, pointers, fifo)

            peer = stack.enter_context(server.accept()[0])
            stream = stack.enter_context(peer.makefile("rb"))
            request = login_attempt(peer, stream, user, "test", {"type": "success"})
            assert process.wait(timeout=10) == 0
            command = shlex.split(" ".join(request["cmd"]))
            assert command == ["touch", str(root / "chosen")], command
            subprocess.run(command, env=env, check=True)
            assert (root / "chosen").exists()
            assert f"{user}\ta" in remembered.read_text()
    finally:
        remembered.write_bytes(original)
