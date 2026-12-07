"""Sample the real greeter through its first frame and private greetd handoff."""

from collections import deque
from contextlib import ExitStack
import hashlib
from pathlib import Path
from queue import Empty, Queue
import re
import shlex
import socket
import struct
from subprocess import PIPE
from threading import Thread
import time

from bench_proc_memory import snapshot
from bench_stats import cpu_time
from bench_wallpaper_fixture import wallpaper_image
from greeter_cases import child, greeter, keystrokes, login_attempt
from session_env import environment


def frame_timezone(root):
    """Keep the rendered clock within the same minute during a frame comparison."""
    seconds_today = int(time.time()) % (24 * 60 * 60)
    offset = 12 * 60 * 60 + 10 - seconds_today
    header = struct.pack(">5s15x6I", b"TZif2", 0, 0, 0, 0, 1, 4)
    zone = header + struct.pack(">iBB", offset, 0, 0) + b"FIX\0"
    path = root / "frame-zone"
    path.write_bytes(zone * 2 + b"\n\n")

    return str(path)


class RedrawTrace:
    def __init__(self):
        self.events = Queue()
        self.recent = deque(maxlen=16)
        self.allocations = 0
        self.reader = None

    def child(self, stack, argv, env):
        stack.callback(self.join)
        process = child(stack, argv, env, stderr=PIPE)
        self.reader = Thread(target=self.read, args=(process.stderr,))
        self.reader.start()

        return process

    def join(self):
        if self.reader is not None:
            self.reader.join()

    def read(self, stream):
        for line in stream:
            self.recent.append(line)

            if b"level=Warn " in line or b"level=Error " in line:
                self.events.put(("error", line))

            if b".create_buffer(" in line and b"wl_shm_pool" in line:
                self.allocations += 1

            event = re.match(
                rb"\[\s*([\d.]+)\].*wl_(keyboard|surface)[@#]\d+\.(key|commit)(?:, )?\(",
                line,
            )

            if event is not None:
                self.events.put((event[3].decode(), float(event[1])))

    def redraw(self, fifo, code):
        while not self.events.empty():
            kind, value = self.events.get_nowait()

            if kind == "error":
                raise AssertionError(value)

        keystrokes(fifo, code)
        received = None

        while True:
            try:
                kind, value = self.events.get(timeout=3)
            except Empty as error:
                raise AssertionError(list(self.recent)) from error

            if kind == "key" and received is None:
                received = value
            elif kind == "commit" and received is not None:
                return value - received
            elif kind == "error":
                raise AssertionError(value)


def measure_greeter(root, binaries, renderer, size, pixels, redraws=False, photo=False):
    with ExitStack() as stack:
        env = environment(root, binaries, renderer)
        trace = RedrawTrace() if redraws else None

        if photo:
            image = wallpaper_image(binaries / "wm-bench", root, size)
            settings = root / "greeter.conf"
            settings.write_text(f"wallpaper {{\n path = {image}\n}}\n")
            env["STILRA_DEFAULT_CONFIG"] = str(settings)

        if trace is not None:
            env["WM_TEST_TIME_SCALE"] = "20"
            greeter_shim = root / "bin/stilra-greeter"
            binary = shlex.quote(str(binaries / "stilra-greeter"))
            greeter_shim.write_text(f'#!/bin/sh\nWAYLAND_DEBUG=client exec {binary} "$@"\n')
            greeter_shim.chmod(0o700)

        if pixels:
            frames = root / "greeter-frames"
            frames.mkdir()
            env["WM_TEST_ANIMATION_FRAMES"] = str(frames)
            env["TZ"] = frame_timezone(root)

        server = stack.enter_context(socket.socket(socket.AF_UNIX))
        server.bind(env["GREETD_SOCK"])
        server.listen(1)
        start = time.monotonic_ns()
        wall_start = time.time_ns()
        process = greeter(stack, env, renderer, child if trace is None else trace.child, size=size)
        drawn = time.monotonic_ns() - start
        components = {"stilra-greeter", "wm"}
        active = snapshot([process.pid], components)
        time.sleep(0.65 if redraws or photo else 0.25)
        settled = snapshot([process.pid], components)
        row = dict(phase="greeter", active=active, settled=settled, greeter_drawn_ns=drawn)

        if pixels:
            saved_frames = sorted(frames.glob("*.ppm"))
            first, frame = saved_frames[0], saved_frames[-1]
            image = frame.read_bytes()
            row["frame_sha256"] = hashlib.sha256(image).hexdigest()
            row["first_saved_frame_ns"] = first.stat().st_mtime_ns - wall_start

            if photo:
                photo_frames = []

                for saved in saved_frames:
                    with saved.open("rb") as stream:
                        stream.seek(-3, 2)

                        if stream.read() == image[-3:]:
                            photo_frames.append(saved)

                assert photo_frames and first != photo_frames[0], "photo greeter never repainted"
                row["photo_ready_ns"] = photo_frames[0].stat().st_mtime_ns - wall_start

        if trace is not None:
            fifo = root / "keyboard"
            (client,) = (item["pid"] for item in settled if item["name"] == "stilra-greeter")
            start_cpu = cpu_time(client)
            row["allocations_first_settle"] = trace.allocations
            row["redraw_ms"] = [trace.redraw(fifo, code) for code in (20, 14) * 6]
            row["redraw_cpu_ns"] = cpu_time(client) - start_cpu
            row["allocations_after_redraw"] = trace.allocations
            time.sleep(0.65)
            row["redraw_settled"] = snapshot([process.pid], components)
            row["allocations_second_settle"] = trace.allocations

        keystrokes(root / "keyboard", 20, 18, 31, 20, 28)

        with server.accept()[0] as peer, peer.makefile("rb") as stream:
            request = login_attempt(peer, stream, env["USER"], "test", {"type": "success"})

        assert shlex.split(" ".join(request["cmd"])) == ["stilra-session"], request
        assert process.wait(timeout=10) == 0
        assert not snapshot([process.pid], components)
        return [row, {"phase": "greeter-exited", "active": []}], []
