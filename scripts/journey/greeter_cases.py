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
from session_io import log_lines, recorded_frames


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


def greeter(stack, env, renderer, child, *, size="800x600"):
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
            shutil.which("stilra-greeter", path=env["PATH"]),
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


def greeter_choices(desktop):
    # This compositor reads its own virtual keyboard and has no public Wayland socket.
    root = desktop.home / "greeter-choices"
    root.mkdir()
    fifo = root / "keyboard"
    os.mkfifo(fifo)
    frames = root / "frames"
    frames.mkdir()
    env = desktop.env | {
        "GREETD_SOCK": str(root / "greetd"),
        "WM_TEST_EVDEV": f"keyboard:greeter:{fifo}",
        "WM_TEST_ANIMATION_FRAMES": str(frames),
        "XDG_DATA_DIRS": f"{root}:{desktop.env.get('XDG_DATA_DIRS', '/usr/share')}",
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
            process = greeter(stack, env, env["STILRA_HEADLESS_RENDERER"], child)

            desktop.step("choose a different greeter session and start it")

            # Traverse backward from the password past the two power controls.
            with fifo.open("wb", buffering=0) as keyboard:
                for code, value in ((42, 1), *((15, 1), (15, 0)) * 3, (42, 0)):
                    keyboard.write(struct.pack("<qqHHi", 3, 0, 1, code, value))

                keyboard.write(struct.pack("<qqHHi", 3, 0, 0, 0, 0))

            keystrokes(fifo, 28, 103, 28, 20, 18, 31, 20, 28)
            peer = stack.enter_context(server.accept()[0])
            stream = stack.enter_context(peer.makefile("rb"))
            request = login_attempt(peer, stream, user, "test", {"type": "success"})
            assert process.wait(timeout=10) == 0
            command = shlex.split(" ".join(request["cmd"]))
            assert command == ["touch", str(root / "chosen")]
            subprocess.run(command, env=env, check=True)
            assert (root / "chosen").exists()
            assert f"{user}\ta" in remembered.read_text()
    finally:
        remembered.write_bytes(original)
