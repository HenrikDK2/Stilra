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
SOURCES = 24
STREAMS = 30
SUBSCRIBE = 35
SUBSCRIPTION_EVENT = 66
SET_STREAM_VOLUME = 37
SET_STREAM_MUTE = 69
SET_SOURCE_VOLUME = 38
SET_SOURCE_MUTE = 40
SET_DEFAULT_SOURCE = 45
FACILITY_SOURCE = 1
FACILITY_SERVER = 7
FACILITY_SINK_INPUT = 2
SET_SINK_MUTE = 39
SAMPLE_SPEC = b"a\x03\x02" + struct.pack(">I", 48000)


def sink(volume, muted=False):
    return device(1, b"analog", b"Speakers", volume, 8, string(b"monitor"), muted)


def source(index, name, label, volume, muted=False):
    return device(index, name, label, volume, 0xFFFFFFFF, b"N", muted)


def device(index, name, label, volume, related, related_name, muted=False):
    channels = b"v\x02" + struct.pack(">II", volume, volume)
    latency = b"U" + bytes(8)

    return b"".join(
        [
            number(index),
            string(name),
            string(label),
            SAMPLE_SPEC,
            b"m\x02\x01\x02",
            number(7),
            channels,
            b"1" if muted else b"0",
            number(related),
            related_name,
            latency,
            string(b"PipeWire"),
            number(0),
            b"PN",
            latency,
        ]
    )


def sink_input(index, app, volume, muted=False):
    """One playing application stream named `app` at `volume` (65536 = 100 %)."""
    channels = b"v\x02" + struct.pack(">II", volume, volume)
    latency = b"U" + bytes(8)
    name = app + b"\0"
    blob = b"x" + struct.pack(">I", len(name)) + name
    proplist = b"P" + string(b"application.name") + number(len(name)) + blob + b"N"

    return b"".join(
        [
            number(index),
            string(b"playback"),
            number(0),
            number(1),
            number(1),
            SAMPLE_SPEC,
            b"m\x02\x01\x02",
            channels,
            latency,
            latency,
            string(b"speex"),
            string(b"PipeWire"),
            b"1" if muted else b"0",
            proplist,
        ]
    )


class Pulse:
    def __init__(self, stream, streams=b"", sources=b"", default_source=None):
        self.stream = stream
        self.streams = streams
        self.sources = sources
        self.default_source = default_source

    def request(self, command):
        return self.read_request(command)[0]

    def read_request(self, command):
        header = self.stream.read(20)
        size = struct.unpack_from(">I", header)[0]
        body = self.stream.read(size)
        assert body.startswith(number(command) + b"L")

        return struct.unpack_from(">I", body, 6)[0], body[10:]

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
        self.answer(SERVER_INFO, self.server_info())
        self.answer(SINKS, sink(65536))
        self.answer(STREAMS, self.streams)
        self.answer(SOURCES, self.sources)

    def server_info(self):
        server = b"".join(map(string, [b"PipeWire", b"1", b"user", b"host"]))
        default = string(self.default_source) if self.default_source else b"N"

        return server + SAMPLE_SPEC + string(b"analog") + default + number(335)

    def update_source(self, name):
        self.default_source = name
        self.send(SUBSCRIPTION_EVENT, 0xFFFFFFFF, number(FACILITY_SERVER) + number(0))
        self.answer(SERVER_INFO, self.server_info())

    def update_inputs(self, sources):
        self.sources = sources
        self.send(SUBSCRIPTION_EVENT, 0xFFFFFFFF, number(FACILITY_SOURCE) + number(0))
        self.answer(SOURCES, sources)

    def set_streams(self, streams):
        """Replaces the stream list (`sink_input`s); the panel re-queries it on the event."""
        event = number(FACILITY_SINK_INPUT) + number(0)
        self.send(SUBSCRIPTION_EVENT, 0xFFFFFFFF, event)
        self.answer(STREAMS, streams)

    def update(self, volume, muted=False):
        self.send(SUBSCRIPTION_EVENT, 0xFFFFFFFF, number(0x10) + number(1))
        self.answer(SINKS, sink(volume, muted))


@contextmanager
def endpoint(current):
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as listener:
        listener.bind(str(current.path / "pulse"))
        listener.listen(1)
        yield listener


@contextmanager
def connected(listener, streams=b"", sources=b"", default_source=None):
    """Accepts the panel and answers its first queries; `streams` holds `sink_input`s."""
    connection, _ = listener.accept()

    with connection, connection.makefile("rwb") as stream:
        peer = Pulse(stream, streams, sources, default_source)
        peer.initialize()
        yield peer
