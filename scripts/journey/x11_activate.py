"""Minimal X11 client for the journey: maps one window, then asks to activate it.

Usage: x11_activate.py CLASS FIFO. After FIFO delivers a byte the client sends
the EWMH `_NET_ACTIVE_WINDOW` request for its own window, as Steam does. Raw
protocol over the socket because no real X11 toolkit app requests activation on
cue and the journey must not wait on timers.
"""

import os
import socket
import struct
import sys


def pad(data):
    return data + b"\0" * (-len(data) % 4)


def cookie(number):
    with open(os.environ["XAUTHORITY"], "rb") as file:
        data = file.read()

    at = 0

    while at < len(data):
        fields = []
        at += 2

        for _ in range(4):
            (length,) = struct.unpack_from(">H", data, at)
            fields.append(data[at + 2 : at + 2 + length])
            at += 2 + length

        if fields[1] in (b"", str(number).encode()):
            return fields[2], fields[3]

    return b"", b""


class Connection:
    def __init__(self):
        number = int(os.environ["DISPLAY"].split(":")[1].split(".")[0])
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.connect(f"/tmp/.X11-unix/X{number}")
        name, auth = cookie(number)
        self.socket.sendall(
            struct.pack("<BxHHHHxx", ord("l"), 11, 0, len(name), len(auth)) + pad(name) + pad(auth)
        )
        head = self.read(8)
        assert head[0] == 1, "X11 setup refused"
        body = self.read(struct.unpack_from("<H", head, 6)[0] * 4)
        base = struct.unpack_from("<I", body, 4)[0]
        vendor, formats = struct.unpack_from("<H", body, 16)[0], body[21]
        screen = 32 + len(pad(bytes(vendor))) + 8 * formats
        self.root = struct.unpack_from("<I", body, screen)[0]
        self.white = struct.unpack_from("<I", body, screen + 8)[0]
        self.base = base
        self.ids = 0

    def read(self, count):
        data = b""

        while len(data) < count:
            chunk = self.socket.recv(count - len(data))
            assert chunk, "X11 connection closed"
            data += chunk

        return data

    def new_id(self):
        self.ids += 1
        return self.base + self.ids

    def request(self, opcode, data, body):
        body = pad(body)
        self.socket.sendall(struct.pack("<BBH", opcode, data, 1 + len(body) // 4) + body)

    def atom(self, name):
        self.request(16, 0, struct.pack("<HH", len(name), 0) + name.encode())

        while True:
            reply = self.read(32)

            if reply[0] == 1:
                return struct.unpack_from("<I", reply, 8)[0]

    def property(self, window, name, kind, fmt, value):
        count = len(value) // (fmt // 8)
        self.request(18, 0, struct.pack("<IIIB3xI", window, name, kind, fmt, count) + value)


def main(label, fifo):
    x = Connection()
    window = x.new_id()
    # CWBackPixel white: the server repaints the whole tile after wm resizes it.
    x.request(
        1, 0, struct.pack("<IIhhHHHHIII", window, x.root, 0, 0, 300, 200, 0, 1, 0, 2, x.white)
    )
    x.property(window, 67, 31, 8, f"{label}\0{label}\0".encode())
    x.property(window, x.atom("_NET_WM_PID"), 6, 32, struct.pack("<I", os.getpid()))
    x.request(8, 0, struct.pack("<I", window))
    active = x.atom("_NET_ACTIVE_WINDOW")

    with open(fifo, "rb") as trigger:
        trigger.read(1)

    message = struct.pack("<BBHII5I", 33, 32, 0, window, active, 1, 0, 0, 0, 0)
    x.request(25, 0, struct.pack("<II", x.root, 0x180000) + message)

    # The second byte closes the window.
    with open(fifo, "rb") as trigger:
        trigger.read(1)


if __name__ == "__main__":
    main(*sys.argv[1:3])
