"""Private Pulse peer shared by the dashboard and media-key interactions."""

import os
import socket
import socketserver
import struct
import subprocess
import sys
import time
from contextlib import contextmanager
from pathlib import Path


def number(value):
    return b"L" + struct.pack(">I", value)


def string(value):
    return b"t" + value + b"\0"


SAMPLE = b"a\x03\x02" + struct.pack(">I", 48000)
LATENCY = b"U" + bytes(8)


class Client(socketserver.StreamRequestHandler):
    def handle(self):
        while header := self.rfile.read(20):
            size = struct.unpack_from(">I", header)[0]
            body = self.rfile.read(size)
            command = struct.unpack_from(">I", body, 1)[0]
            tag = body[5:10]
            reply = number(2) + tag + self.answer(command, body[10:])
            wire = struct.pack(">II", len(reply), 0xFFFFFFFF) + bytes(12)
            self.wfile.write(wire + reply)

            if command == 24 and "WM_BENCH_WATCHERS" in os.environ:  # Initial source list
                print(f"audio_snapshot {time.monotonic_ns()}", flush=True)

    def answer(self, command, body):
        if command == 8:  # AUTH
            return number(35)

        if command == 9:  # SET_CLIENT_NAME
            return number(3)

        if command == 20:  # GET_SERVER_INFO
            return (
                b"".join(map(string, (b"Journey", b"1", b"user", b"host")))
                + SAMPLE
                + string(b"analog")
                + b"N"
                + number(335)
            )

        if command == 22:  # GET_SINK_INFO_LIST
            volumes = struct.pack(">II", self.server.volume, self.server.volume)
            return (
                number(1)
                + string(b"analog")
                + string(b"Speakers")
                + SAMPLE
                + b"m\x02\x01\x02"
                + number(7)
                + b"v\x02"
                + volumes
                + b"0"
                + number(8)
                + string(b"monitor")
                + LATENCY
                + string(b"PipeWire")
                + number(0)
                + b"PN"
                + LATENCY
            )

        if command == 36:  # SET_SINK_VOLUME
            assert body[-10:-8] == b"v\x02", body
            self.server.volume = struct.unpack_from(">I", body, len(body) - 8)[0]
            print(f"volume {self.server.volume}", flush=True)
        else:
            assert command in (24, 30, 35), command  # sources, sink inputs, subscribe

        return b""


@contextmanager
def pulse(env):
    socket_path = Path(env["HOME"]) / "pulse"
    command = [sys.executable, Path(__file__).resolve(), socket_path]

    with subprocess.Popen(command, stdout=subprocess.PIPE, env=env) as peer:
        try:
            assert peer.stdout.readline() == b"ready\n"
            yield peer.stdout
        finally:
            peer.terminate()
            peer.wait(timeout=10)

            if socket_path.exists():
                socket_path.unlink()


if __name__ == "__main__":
    with socketserver.ThreadingUnixStreamServer(sys.argv[1], Client) as server:
        server.daemon_threads = True
        server.volume = 32768
        print("ready", flush=True)
        server.serve_forever()
