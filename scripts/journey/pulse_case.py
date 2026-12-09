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
SET_DEFAULT_SOURCE = 45
SERVER_CHANGED = number(66) + number(0xFFFFFFFF) + number(0x17) + number(0)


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


def playback(volume, muted, *, index=25, label=b"Journey video player playback stream"):
    return (
        number(index)
        + string(label)
        + number(7)
        + number(3)
        + number(1)
        + SAMPLE
        + b"m\x02\x01\x02v\x02"
        + struct.pack(">II", volume, volume)
        + LATENCY * 2
        + string(b"auto")
        + string(b"PipeWire")
        + (b"1" if muted else b"0")
        + b"PN"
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

            if command in (37, 69):
                changed = number(66) + number(0xFFFFFFFF) + number(0x12) + number(25)
                wire = struct.pack(">II", len(changed), 0xFFFFFFFF) + bytes(12)
                self.wfile.write(wire + changed)

            if command == SET_DEFAULT_SOURCE:
                wire = struct.pack(">II", len(SERVER_CHANGED), 0xFFFFFFFF) + bytes(12)
                self.wfile.write(wire + SERVER_CHANGED)

            if command == 24 and "WM_BENCH_WATCHERS" in os.environ:  # Initial source list
                print(f"audio_snapshot {time.monotonic_ns()}", flush=True)

    def answer(self, command, body):
        if command == 8:  # AUTH
            return number(35)

        if command == 9:  # SET_CLIENT_NAME
            return number(3)

        if command == 20:  # GET_SERVER_INFO
            default_source = self.server.default_source
            return (
                b"".join(map(string, (b"Journey", b"1", b"user", b"host")))
                + SAMPLE
                + string(b"fiio" if self.server.preview == "long-names" else b"analog")
                + (string(default_source) if self.server.microphone else b"N")
                + number(335)
            )

        if command == 22:  # GET_SINK_INFO_LIST
            label = (
                b"Speakers on the built-in studio audio interface"
                if self.server.dashboard and not self.server.preview
                else b"Speakers"
            )
            speakers = device(1, b"analog", label, self.server.volume, 8, string(b"monitor"))

            if self.server.dashboard and self.server.preview == "long-names":
                return device(
                    1,
                    b"analog",
                    b"Starship/Matisse HD Audio Controller Analog Stereo",
                    self.server.volume,
                    8,
                    string(b"monitor"),
                ) + b"".join(
                    device(index, name, label, 45056, index + 7, string(name + b"-monitor"))
                    for index, name, label in (
                        (2, b"fiio", b"FIIO K17 Analog Stereo"),
                        (3, b"hdmi", b"HDMI / DisplayPort 3 Digital Stereo"),
                        (4, b"spdif", b"Digital Audio (S/PDIF) Pro Output"),
                    )
                )

            if self.server.dashboard:
                volume = 24904 if self.server.preview else 45056
                outputs = speakers + device(
                    2, b"usb", b"Headphones", volume, 9, string(b"usb-monitor")
                )

                if self.server.device_list:
                    outputs += device(3, b"hdmi", b"HDMI", 65536, 12, string(b"hdmi-monitor"))
                    outputs += device(
                        4, b"spdif", b"Digital Audio", 65536, 13, string(b"spdif-monitor")
                    )

                return outputs

            return speakers

        if command == 24 and self.server.microphone:
            monitor = device(8, b"monitor", b"Monitor", 65536, 1, string(b"analog"))
            microphone = device(
                10, b"mic", b"Microphone", 65536, 0xFFFFFFFF, b"N", self.server.muted
            )

            if self.server.dashboard and self.server.preview == "long-names":
                long_mic = device(
                    10,
                    b"mic",
                    b"RODE NT-USB Analog Stereo",
                    45056,
                    0xFFFFFFFF,
                    b"N",
                    self.server.muted,
                )
                others = (
                    (11, b"usb-mic", b"Starship/Matisse HD Audio Controller Analog Stereo"),
                    (12, b"cam", b"Logitech BRIO Ultra HD Webcam Analog Stereo"),
                    (13, b"line", b"Scarlett 2i2 USB Analog Stereo"),
                )

                return (
                    monitor
                    + long_mic
                    + b"".join(
                        device(index, name, label, 45056, 0xFFFFFFFF, b"N")
                        for index, name, label in others
                    )
                )

            if self.server.dashboard:
                if self.server.preview == "four-outputs":
                    return monitor + microphone

                volume = 42599 if self.server.preview else 45056
                usb = device(11, b"usb-mic", b"USB microphone", volume, 0xFFFFFFFF, b"N")
                return monitor + microphone + usb

            return monitor + microphone

        if command == 30 and self.server.dashboard:
            if self.server.preview == "silent":
                return b""

            if self.server.preview:
                return playback(
                    39322, False, label="Firefox — Weekly design review in the browser".encode()
                ) + playback(27526, False, index=26, label=b"Music")

            return playback(self.server.stream_volume, self.server.stream_muted)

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
        elif command == 37 and self.server.dashboard:
            assert body.startswith(number(25) + b"v\x02"), body
            self.server.stream_volume = struct.unpack_from(">I", body, 7)[0]
            print(f"playback volume {self.server.stream_volume}", flush=True)
        elif command == SET_DEFAULT_SOURCE and self.server.device_list:
            assert body in (string(b"mic"), string(b"usb-mic")), body
            self.server.default_source = body[1:-1]
            print("default source", self.server.default_source.decode(), flush=True)
        elif command == 69 and self.server.dashboard:
            assert body in (number(25) + b"0", number(25) + b"1"), body
            self.server.stream_muted = body.endswith(b"1")
            print(f"playback muted {int(self.server.stream_muted)}", flush=True)
        else:
            assert command in (24, 30, 35), command  # sources, sink inputs, subscribe

        return b""


@contextmanager
def pulse(env, *, microphone=False, dashboard=False, device_list=False):
    socket_path = Path(env["HOME"]) / "pulse"
    command = [sys.executable, Path(__file__).resolve(), socket_path]

    if microphone:
        command.append("--microphone")

    if dashboard:
        command.append("--dashboard")

    if device_list:
        command.append("--device-list")

    with subprocess.Popen(command, stdout=subprocess.PIPE, env=env) as peer:
        try:
            assert peer.stdout.readline() == b"ready\n"
            yield peer.stdout
        finally:
            peer.terminate()
            peer.wait(timeout=10)

            if socket_path.exists():
                socket_path.unlink()


def dashboard_audio(stack, env, cases, *, device_list):
    if {"panel-dashboard", "panel-dock", "dock-peek"}.intersection(cases):
        return stack.enter_context(
            pulse(
                env,
                dashboard=True,
                microphone=device_list or env.get("WM_TEST_PANEL_AUDIO_INPUTS") == "yes",
                device_list=device_list,
            )
        )


if __name__ == "__main__":
    with socketserver.ThreadingUnixStreamServer(sys.argv[1], Client) as server:
        server.daemon_threads = True
        server.volume = 32768
        server.microphone = "--microphone" in sys.argv
        server.dashboard = "--dashboard" in sys.argv
        server.preview = os.environ.get("WM_TEST_PANEL_AUDIO_PREVIEW")
        server.device_list = "--device-list" in sys.argv or server.preview == "four-outputs"

        if server.device_list:
            server.default_source = b"monitor"
        else:
            server.default_source = (
                b"usb-mic" if server.preview in ("usb", "long-names") else b"mic"
            )
        server.stream_volume = 32768
        server.stream_muted = False
        server.muted = os.environ.get("WM_TEST_PANEL_MIC_MUTED") == "yes"
        server.source_writes = 0
        print("ready", flush=True)
        server.serve_forever()
