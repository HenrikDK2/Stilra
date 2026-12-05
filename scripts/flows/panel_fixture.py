"""Panel with private system and session buses, `panel-fixtures` services and a pointer driver."""

import os
import queue
import re
import subprocess
import threading
from contextlib import ExitStack, contextmanager
from pathlib import Path

from flow_session import BIN, line, session
from panel_audio_fixture import connected, endpoint
from session_io import dump_frame

SIZE = "800x720"
HEIGHT = 720
# Level cells from the chevron upward (volume needs a Pulse endpoint, so it is absent here).
LEVELS = {"media": 0, "battery": 1, "notifications": 2, "brightness": 3, "volume": 4}
FRAME_READY = b"panel-frame-ready"


def panel_config():
    """Light theme with the bundled test font and the stock palette."""
    font = Path(__file__).resolve().parents[2] / "libs/font/tests/fixtures/NotoSans.ttf"

    return (
        f"panel {{\n    font = {font}\n    mono = {font}\n"
        "    theme = light\n    dock = flow-client\n}\n"
    )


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


class Lines:
    """Lines of a process stream, read on a thread so that old lines can be dropped."""

    def __init__(self, stream):
        self.queue = queue.Queue()
        threading.Thread(target=self.pump, args=(stream,), daemon=True).start()

    def pump(self, stream):
        for raw in stream:
            self.queue.put(raw)

    def drop_old(self):
        """Forgets every line that arrived so far."""
        while not self.queue.empty():
            self.queue.get_nowait()

    def wait(self, pattern):
        """Blocks until a line matches `pattern`; returns it."""
        while True:
            raw = self.queue.get()

            if re.search(pattern, raw):
                return raw


class Fixture:
    """A started panel session: `bus` services print events, `panel` logs its Wayland traffic."""

    def __init__(self, current, services, panel, width):
        self.width = width
        self.current = current
        self.services = Lines(services.stdout) if services else None
        self.panel = Lines(panel.stderr)
        self.pointer = Pointer(current)

    def event(self, pattern):
        """Blocks until a fixture prints a line matching `pattern`."""
        return self.services.wait(pattern)

    def frame_ready(self):
        self.panel.wait(FRAME_READY)

    def frame(self):
        return dump_frame(self.current.fd, self.current.path / "frame").split(b"\n255\n", 1)[1]

    def until(self, predicate):
        """Blocks on panel frames until `predicate(frame)` holds; returns that frame."""
        while True:
            self.panel.drop_old()
            frame = self.frame()

            if predicate(frame):
                return frame

            try:
                self.frame_ready()
            except TimeoutError:
                self.shot("stalled")
                raise

    def pixel(self, frame, x, y):
        start = 3 * (self.width * y + x)

        return frame[start : start + 3]

    def region(self, frame, center, half=9):
        """Set of colors in the square of `half` px around `center`."""
        x, y = center

        return {
            self.pixel(frame, px, py)
            for px in range(x - half, x + half + 1)
            for py in range(y - half, y + half + 1)
        }

    def has_icon(self, frame, center):
        return len(self.region(frame, center)) > 1

    def rail_ready(self, *centers):
        """Blocks until every rail cell in `centers` shows an icon."""
        return self.until(lambda frame: all(self.has_icon(frame, c) for c in centers))

    def shot(self, name):
        """Saves the current frame as `$PANEL_SHOTS_DIR/<name>.ppm` when that is set."""
        directory = os.environ.get("PANEL_SHOTS_DIR")

        if directory:
            dump = dump_frame(self.current.fd, self.current.path / "frame")
            (Path(directory) / f"{name}.ppm").write_bytes(dump)

    def key(self, *keys):
        self.current.send(*keys)


def broker(current, address):
    config_file = current.env.get("DBUS_TEST_SESSION_CONFIG")
    process = current.process(
        [
            "dbus-daemon",
            f"--config-file={config_file}" if config_file else "--session",
            "--nofork",
            "--print-address=1",
            f"--address={address}",
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    )
    line(process.stdout, b"unix:path=")


@contextmanager
def started(*fixtures, size=SIZE, extra_env=None, audio=None, config=None, debug=True):
    """Session with both buses, the named fixtures and a panel. Yields a `Fixture`.

    `audio` (bytes of `sink_input` streams, possibly empty) adds a Pulse endpoint with
    one output; the fixture keeps it as `pulse`."""
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": size, **(extra_env or {})}

    with session("--size", size, env=env, config=config) as current, ExitStack() as stack:
        listener = audio is not None and stack.enter_context(endpoint(current))
        current.env["WM_PANEL_BACKLIGHT_ROOT"] = str(current.path / "lights")
        broker(current, current.env["DBUS_SESSION_BUS_ADDRESS"])
        broker(current, current.env["DBUS_SYSTEM_BUS_ADDRESS"])
        services = fixtures and current.process(
            [BIN / "examples/panel-fixtures", *fixtures], stdout=subprocess.PIPE
        )

        # The `power` fixture serves two bus names.
        names = [name.split(":")[0] for name in fixtures]
        ready = len(names) + names.count("power")

        for _ in range(ready):
            line(services.stdout, b"^ready")

        path = current.path / "panel-config"
        path.write_text(panel_config())
        panel = current.process(
            [BIN / "panel", "--config", path],
            env={"WAYLAND_DEBUG": "1" if debug else None},
            stderr=subprocess.PIPE,
        )

        fixture = Fixture(current, services, panel, int(size.split("x")[0]))
        fixture.pulse = listener and stack.enter_context(connected(listener, audio))

        yield fixture
