"""Sample the real greeter through its first frame and private greetd handoff."""

from contextlib import ExitStack
import hashlib
from pathlib import Path
import shlex
import socket
import time

from bench_proc_memory import snapshot
from greeter_cases import child, greeter, keystrokes, login_attempt
from session_env import environment


def measure_greeter(root, binaries, renderer, size, pixels):
    with ExitStack() as stack:
        env = environment(root, binaries, renderer)

        if pixels:
            frames = root / "greeter-frames"
            frames.mkdir()
            env["WM_TEST_ANIMATION_FRAMES"] = str(frames)

        server = stack.enter_context(socket.socket(socket.AF_UNIX))
        server.bind(env["GREETD_SOCK"])
        server.listen(1)
        start = time.monotonic_ns()
        process = greeter(stack, env, renderer, child, size=size)
        drawn = time.monotonic_ns() - start
        components = {"stilra-greeter", "wm"}
        active = snapshot([process.pid], components)
        time.sleep(0.25)
        settled = snapshot([process.pid], components)
        row = dict(phase="greeter", active=active, settled=settled, greeter_drawn_ns=drawn)

        if pixels:
            frame = max(frames.glob("*.ppm"))
            row["frame_sha256"] = hashlib.sha256(frame.read_bytes()).hexdigest()

        keystrokes(root / "keyboard", 20, 18, 31, 20, 28)

        with server.accept()[0] as peer, peer.makefile("rb") as stream:
            request = login_attempt(peer, stream, env["USER"], "test", {"type": "success"})

        assert shlex.split(" ".join(request["cmd"])) == ["stilra-session"], request
        assert process.wait(timeout=10) == 0
        assert not snapshot([process.pid], components)
        return [row, {"phase": "greeter-exited", "active": []}], []
