"""Fakes for the osd flows: a Pulse server with a microphone, and a logind on a private bus."""

import os
import struct
import subprocess as sp
from contextlib import contextmanager
from pathlib import Path

from flow_session import BIN, line
from panel_audio_fixture import (
    AUTH,
    CLIENT_NAME,
    SAMPLE_SPEC,
    SERVER_INFO,
    SINKS,
    STREAMS,
    SUBSCRIBE,
    Pulse,
    connected,
    endpoint,
    number,
    string,
)
from picker_flow import FONT_CONFIG as PANEL_FONT_CONFIG, bus

SOURCES = 24
SET_SINK_VOLUME = 36
SET_SINK_MUTE = 39
SET_SOURCE_MUTE = 40
LOGIND = "org.freedesktop.login1"

# The shared font settings, with the panel off: it would take the fake Pulse connection.
FONT_CONFIG = "panel = off\n" + PANEL_FONT_CONFIG

__all__ = ["FONT_CONFIG", "connected", "endpoint", "bus"]


def entry(index, name, volume):
    """A sink or source list entry: both use the same layout."""
    channels = b"v\x02" + struct.pack(">II", volume, volume)
    latency = b"U" + bytes(8)

    return b"".join(
        [
            number(index),
            string(name),
            string(name),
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


class OsdPulse(Pulse):
    """A Pulse peer that also answers the source query osd makes."""

    volume = 32768

    def initialize(self):
        self.answer(AUTH, number(35))
        self.answer(CLIENT_NAME, number(3))
        self.answer(SUBSCRIBE, b"")
        server = b"".join(map(string, [b"PipeWire", b"1", b"user", b"host"]))
        defaults = string(b"analog") + string(b"mic") + number(335)
        self.answer(SERVER_INFO, server + SAMPLE_SPEC + defaults)
        self.answer(SINKS, entry(1, b"analog", self.volume))
        self.answer(STREAMS, b"")
        self.answer(SOURCES, entry(2, b"mic", 65536))

    def command(self):
        """Next request osd sends: (command id, arguments after the tag)."""
        header = self.stream.read(20)
        body = self.stream.read(struct.unpack_from(">I", header)[0])

        return struct.unpack_from(">I", body, 1)[0], body[10:]

    def volume_request(self):
        """The volume osd set, as a Pulse volume of the first channel."""
        command, args = self.command()
        assert command == SET_SINK_VOLUME, command

        return struct.unpack_from(">I", args, 8)[0]

    def mute_request(self, expected_command):
        """Whether osd muted: asserts the command id and the sink or source index."""
        command, args = self.command()
        assert command == expected_command, command

        return args[6:7] == b"1"


@contextmanager
def pulse(listener):
    """Accept osd's Pulse connection and run the handshake."""
    connection, _ = listener.accept()

    with connection, connection.makefile("rwb") as stream:
        peer = OsdPulse(stream)
        peer.initialize()
        yield peer


@contextmanager
def logind(session_env_name="DBUS_SYSTEM_BUS_ADDRESS"):
    """A private bus whose `org.freedesktop.login1` echoes every call.

    Yields `(env, calls)`: the environment that points osd at the bus and a function that
    waits for the next call of a member and returns its argument lines.
    """
    with bus() as address:
        match = f"type='method_call',destination='{LOGIND}'"
        owner = f"type='signal',member='NameOwnerChanged',arg0='{LOGIND}'"
        monitor = sp.Popen(
            ["dbus-monitor", "--address", address, owner, match],
            stdout=sp.PIPE,
            start_new_session=True,
        )
        service = None

        try:
            line(monitor.stdout, b"NameAcquired")
            environment = dict(os.environ, DBUS_SESSION_BUS_ADDRESS=address)
            service = sp.Popen(
                ["dbus-test-tool", "echo", f"--name={LOGIND}"],
                env=environment,
                start_new_session=True,
                stdout=sp.DEVNULL,
            )
            line(monitor.stdout, LOGIND.encode())

            def call(member, arguments):
                line(monitor.stdout, f"member={member}".encode())

                for argument in arguments:
                    line(monitor.stdout, argument.encode())

            yield {session_env_name: address}, call
        finally:
            for process in (monitor, service):
                if process is not None:
                    process.kill()
                    process.wait()


def maybe_dump(current, name):
    """Write the frame to `$OSD_FRAME_DIR/<name>.ppm` when that variable is set (design review)."""
    directory = os.environ.get("OSD_FRAME_DIR")

    if directory:
        (Path(directory) / f"{name}.ppm").write_bytes(current.frame().ppm())


def osd(current, *words, debug=False, env=None):
    """Run `osd words...` in the session; with `debug`, stderr carries the Wayland trace."""
    merged = dict(env or {})

    if debug:
        merged["WAYLAND_DEBUG"] = "1"

    return current.process([BIN / "osd", *words], env=merged, stderr=sp.PIPE)
