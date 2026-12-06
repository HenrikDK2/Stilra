"""Time interaction frames of the installed editor, calibration and power menu clients."""

from collections import deque
import os
import re
import shutil
import struct
import subprocess as sp

import bench_session as bench
from bench_drag import PointerClient
from bench_stats import counters
from bench_session import CLOCK, TIMEOUT, WARMUP, receive, session
from desktop_wallpaper import wallpaper
from directory_events import DirectoryEvents, MOVED_TO

OBJECT = r"[#@]"
SURFACE_ROLE = re.compile(r"\.(?:get_layer_surface|get_xdg_surface)\(.*?wl_surface[#@](\d+)")
STAMP = re.compile(r"^\[\s*([\d.]+)\]")
PROTOCOL = re.compile(r"(?:^|\])\s*(?:<-|->) \w+[#@]\d+\.")
CONFIGURE = r"\.ack_configure\("
EVENT_ARGUMENTS = r"(?:,\s*)?\("
KEYBOARD_ENTER = rf"wl_keyboard{OBJECT}\d+\.enter{EVENT_ARGUMENTS}"
KEY_PRESS = rf"wl_keyboard{OBJECT}\d+\.key{EVENT_ARGUMENTS}.*?,\s*1\)"
LEFT_RELEASE = rf"wl_pointer{OBJECT}\d+\.button{EVENT_ARGUMENTS}.*?,\s*272,\s*0\)"


class ClientFrames:
    def __init__(self, desktop, executable, *arguments):
        self.client = desktop.process(
            [desktop.bench.with_name(executable), *arguments],
            env=desktop.env
            | {"WAYLAND_DEBUG": "client", "XDG_PICTURES_DIR": str(desktop.path / "Pictures")},
            stdout=sp.PIPE,
            stderr=sp.STDOUT,
        )
        self.recent = deque(maxlen=12)
        self.focused = False
        self.pending_stamp = None
        surface = self.wait(SURFACE_ROLE, timed=False)[1]
        self.surface = rf"wl_surface{OBJECT}{surface}"

    def wait(self, pattern, *, timed=True):
        deadline = CLOCK() + int(TIMEOUT * 1e9)

        while (remaining := (deadline - CLOCK()) / 1e9) > 0:
            try:
                line = receive(self.client, timeout=remaining)
            except TimeoutError:
                break

            self.recent.append(line)
            stamp = STAMP.match(line)

            if stamp:
                # The backend prints the stamp and message in separate writes.
                self.pending_stamp = round(float(stamp[1]) * 1e6)

            if not PROTOCOL.search(line):
                continue

            ns = self.pending_stamp
            self.pending_stamp = None
            self.focused |= bool(re.search(KEYBOARD_ENTER, line))
            match = re.search(pattern, line)

            if match:
                if timed and ns is None:
                    raise ValueError(f"{self.client.args}: missing Wayland timestamp: {line}")

                return ns, match[1] if match.lastindex else None

        raise TimeoutError(f"{self.client.args}: missing {pattern}\n" + "\n".join(self.recent))

    def paint(self, event):
        start, _ = self.wait(event)
        end, _ = self.wait(self.surface + r"\.commit\(")

        return end - start

    def mapped(self):
        paint = self.paint(CONFIGURE)

        if not self.focused:
            self.wait(KEYBOARD_ENTER, timed=False)

        return paint

    def exited(self):
        if self.client.wait(timeout=TIMEOUT):
            raise RuntimeError(f"{self.client.args} failed")


def drag(pointer, start, end):
    pointer.command(f"move {start[0]} {start[1]}")
    pointer.command("button left down")
    pointer.command(f"move {end[0]} {end[1]}")
    pointer.command("button left up")


def editor_frames(count):
    opening, annotation, save = [], [], []

    with session() as desktop:
        pointer = PointerClient(desktop)
        folder = desktop.path / "Pictures" / "Screenshots"
        folder.mkdir(parents=True)

        for _ in desktop.trials(count):
            editor = ClientFrames(desktop, "screenshot")
            opening.append(editor.mapped())
            drag(pointer, (230, 230), (690, 480))
            editor.paint(LEFT_RELEASE)
            pointer.command("move 338 504")
            pointer.command("button left down")
            pointer.command("button left up")
            editor.paint(LEFT_RELEASE)
            drag(pointer, (265, 266), (337, 319))
            annotation.append(editor.paint(LEFT_RELEASE))

            with DirectoryEvents(folder, MOVED_TO) as events:
                start = desktop.send("Ctrl+s")
                names = events.names(timeout=TIMEOUT)
                saved = next((name for name in names if name.endswith(b".png")), None)
                save.append(CLOCK() - start)

            if saved is None:
                raise TimeoutError("screenshot editor did not publish the annotated PNG")

            editor.exited()
            path = folder / os.fsdecode(saved)

            with path.open("rb") as image:
                header = image.read(24)

            if header[:16] != b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR":
                raise ValueError(f"{path}: missing PNG header")

            if struct.unpack_from(">II", header, 16) != (460, 250):
                raise ValueError(f"{path}: crop size differs from the pointer selection")

            path.unlink()

        desktop.finish()

    return {
        "Editor configure to commit": opening[WARMUP:],
        "Editor annotate to commit": annotation[WARMUP:],
        "Editor save to publish": save[WARMUP:],
    }


def calibrate_frames(count):
    samples = []

    with session() as desktop:
        client = ClientFrames(desktop, "wm-calibrate", "--dry-run")
        client.mapped()

        for index in desktop.trials(count):
            desktop.send("Right" if index % 2 else "Left")
            samples.append(client.paint(KEY_PRESS))

        desktop.send("Escape")
        client.exited()
        desktop.finish()

    return {"Calibrate adjust to commit": samples[WARMUP:]}


def osd_frames(count):
    show, hide = [], []

    with session() as desktop:
        for _ in desktop.trials(count):
            client = ClientFrames(desktop, "osd", "power")
            show.append(client.mapped())
            start = desktop.send("Escape")
            client.exited()
            hide.append(CLOCK() - start)

        desktop.finish()

    return {"Power menu show commit": show[WARMUP:], "Power menu hide": hide[WARMUP:]}


def lock_frames(count):
    latency, cpu = [], []

    with session() as desktop:
        image = bench.wallpaper_image(desktop.bench, desktop.path, bench.SIZE)
        env = desktop.env | {"LOCK_WALLPAPER": str(image), "LOCK_HELPER": shutil.which("true")}

        for _ in desktop.trials(count):
            start = CLOCK()
            client = desktop.process([desktop.bench.with_name("lock")], env=env, stdout=sp.PIPE)
            receive(client, "drawn")
            latency.append(CLOCK() - start)
            cpu.append(counters(client.pid).cpu_ns)
            desktop.send("a")
            desktop.send("Return")

            if client.wait(timeout=TIMEOUT):
                raise RuntimeError("lock failed to unlock")

        desktop.finish()

    return {
        "Lock launch to drawn": latency[WARMUP:],
        "Lock startup CPU/event": [sum(cpu[WARMUP:]) // count],
    }


FRAME_SCENARIOS = (wallpaper, editor_frames, calibrate_frames, osd_frames, lock_frames)
COMPONENT_SCENARIOS = (
    *(scenario.__name__ for scenario in FRAME_SCENARIOS),
    "wallpaper_kernels",
    "mpris_events",
)


def component_workloads(only):
    for scenario in FRAME_SCENARIOS:
        if not only or scenario.__name__ in only:
            yield scenario, "off", "components"
