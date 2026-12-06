"""Panel with private system and session buses, `panel-fixtures` services and a pointer driver."""

import subprocess

from flow_session import BIN, line
from private_bus import private_bus

SIZE = "800x720"
HEIGHT = 720
# Level cells from the chevron upward (volume needs a Pulse endpoint, so it is absent here).
LEVELS = {"media": 0, "battery": 1, "notifications": 2, "brightness": 3, "volume": 4}
FRAME_READY = b"panel-frame-ready"


class Pointer:
    """One persistent virtual pointer: a pressed button survives between commands."""

    def __init__(self, current):
        self.process = current.process(
            [BIN / "wm-bench", "pointer"], stdin=subprocess.PIPE, stdout=subprocess.PIPE
        )
        line(self.process.stdout, b"ready")

    def run(self, *commands):
        self.process.stdin.write("".join(f"{command}\n" for command in commands).encode())
        self.process.stdin.flush()

        for _ in commands:
            line(self.process.stdout, rb"^\d+")

    def move(self, point):
        self.run(f"move {point[0]} {point[1]}")

    def click(self, point, button="left"):
        self.run(f"move {point[0]} {point[1]}", f"button {button} down", f"button {button} up")

    def scroll(self, point, direction, notches=1):
        self.run(f"move {point[0]} {point[1]}", f"scroll {direction} {notches}")

    def drag(self, start, end):
        self.run(
            f"move {start[0]} {start[1]}",
            "button left down",
            f"move {end[0]} {end[1]}",
            "button left up",
        )


def broker(current, address):
    current.stack.enter_context(
        private_bus(
            current.path,
            address,
            env=current.env,
            stderr=subprocess.DEVNULL,
        )
    )
