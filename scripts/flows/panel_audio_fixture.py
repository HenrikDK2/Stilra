"""A private PipeWire-Pulse endpoint for headless rail flows and measurements."""

import socket
import struct
from contextlib import contextmanager


def number(value):
    return b"L" + struct.pack(">I", value)


def string(value):
    return b"t" + value + b"\0"


REPLY = 2
AUTH = 8
CLIENT_NAME = 9
SERVER_INFO = 20
SINKS = 22
STREAMS = 30
SUBSCRIBE = 35
SUBSCRIPTION_EVENT = 66
SAMPLE_SPEC = b"a\x03\x02" + struct.pack(">I", 48000)


def sink(volume):
    channels = b"v\x02" + struct.pack(">II", volume, volume)
    latency = b"U" + bytes(8)

    return b"".join(
        [
            number(1),
            string(b"analog"),
            string(b"Speakers"),
            SAMPLE_SPEC,
            b"m\x02\x01\x02",
            number(7),
            channels,
            b"0",
            number(8),
            string(b"monitor"),
            latency,
            string(b"PipeWire"),
            number(0),
            b"PN",
            latency,
        ]
    )


class Pulse:
    def __init__(self, stream):
        self.stream = stream

    def request(self, command):
        header = self.stream.read(20)
        size = struct.unpack_from(">I", header)[0]
        body = self.stream.read(size)
        assert body.startswith(number(command) + b"L")

        return struct.unpack_from(">I", body, 6)[0]

    def send(self, command, tag, body):
        payload = number(command) + number(tag) + body
        header = struct.pack(">II", len(payload), 0xFFFFFFFF) + bytes(12)
        self.stream.write(header + payload)
        self.stream.flush()

    def answer(self, request, body):
        self.send(REPLY, self.request(request), body)

    def initialize(self):
        self.answer(AUTH, number(35))
        self.answer(CLIENT_NAME, number(3))
        self.answer(SUBSCRIBE, b"")
        server = b"".join(map(string, [b"PipeWire", b"1", b"user", b"host"]))
        self.answer(SERVER_INFO, server + SAMPLE_SPEC + string(b"analog") + b"N" + number(335))
        self.answer(SINKS, sink(65536))
        self.answer(STREAMS, b"")

    def update(self, volume):
        self.send(SUBSCRIPTION_EVENT, 0xFFFFFFFF, number(0x10) + number(1))
        self.answer(SINKS, sink(volume))


@contextmanager
def endpoint(current):
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as listener:
        listener.bind(str(current.path / "pulse"))
        listener.listen(1)
        yield listener


@contextmanager
def connected(listener):
    connection, _ = listener.accept()

    with connection, connection.makefile("rwb") as stream:
        peer = Pulse(stream)
        peer.initialize()
        yield peer
