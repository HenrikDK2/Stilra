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


def device(index, name, label, volume, related, related_name, muted=False):
    return (
        number(index)
        + string(name)
        + string(label)
        + SAMPLE
        + b"m\x02\x01\x02"
        + number(7)
        + b"v\x02"
        + struct.pack(">II", volume, volume)
        + (b"1" if muted else b"0")
        + number(related)
        + related_name
        + LATENCY
        + string(b"PipeWire")
        + number(0)
        + b"PN"
        + LATENCY
    )


class Client(socketserver.StreamRequestHandler):
    def handle(self):
        source_changed = number(66) + number(0xFFFFFFFF) + number(0x11) + number(10)

        while header := self.rfile.read(20):
            size = struct.unpack_from(">I", header)[0]
            body = self.rfile.read(size)
            command = struct.unpack_from(">I", body, 1)[0]
            tag = body[5:10]
            reply = number(2) + tag + self.answer(command, body[10:])
            wire = struct.pack(">II", len(reply), 0xFFFFFFFF) + bytes(12)
            self.wfile.write(wire + reply)

            if command == 40:
                wire = struct.pack(">II", len(source_changed), 0xFFFFFFFF) + bytes(12)
                self.wfile.write(wire + source_changed)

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
                + (string(b"mic") if self.server.microphone else b"N")
                + number(335)
            )

        if command == 22:  # GET_SINK_INFO_LIST
            return device(1, b"analog", b"Speakers", self.server.volume, 8, string(b"monitor"))

        if command == 24 and self.server.microphone:
            monitor = device(8, b"monitor", b"Monitor", 65536, 1, string(b"analog"))
            microphone = device(
                10, b"mic", b"Microphone", 65536, 0xFFFFFFFF, b"N", self.server.muted
            )

            return monitor + microphone

        if command == 36:  # SET_SINK_VOLUME
            assert body[-10:-8] == b"v\x02", body
            self.server.volume = struct.unpack_from(">I", body, len(body) - 8)[0]
            print(f"volume {self.server.volume}", flush=True)
        elif command == 40 and self.server.microphone:
            assert body in (number(10) + b"N0", number(10) + b"N1"), body
            self.server.source_writes += 1

            if self.server.source_writes != 5:
                self.server.muted = body.endswith(b"1")

            print(f"source mic muted={int(self.server.muted)}", flush=True)
        else:
            assert command in (24, 30, 35), command  # sources, sink inputs, subscribe

        return b""


@contextmanager
def pulse(env, *, microphone=False):
    socket_path = Path(env["HOME"]) / "pulse"
    command = [sys.executable, Path(__file__).resolve(), socket_path]

    if microphone:
        command.append("--microphone")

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
        server.microphone = "--microphone" in sys.argv
        server.muted = False
        server.source_writes = 0
        print("ready", flush=True)
        server.serve_forever()
