"""Owner-desktop load for bench-idle, one client mix per scenario.

Each scenario starts its clients in a running flow session and returns a `Load` whose
`run(seconds)` drives them for the measured window and counts client work. Shapes come
from owner capture 20261209T082421: Firefox's 4372x2498 buffer-scale-2 SHM toplevel with
full damage (E1), its bufferless callback-loop subsurface (E3), sampled dmabufs (E9), a
1000 Hz mouse (E2) and the profile banner (E6).
"""

import os
import re
import subprocess as sp
import time

from flow_session import BIN, line

SHM_SIZE = "4372x2498"
# A ~4 MB scale-2 commit, the C1b copy-thread latency A/B: the tiled window fills a small
# output, so its buffer is about 1280x800.
SHM_SMALL = "1280x800"
# Output size of scenarios that do not use the owner's 5120x1440.
SIZES = {"scale2-shm-4mb-30hz": "760x480"}
MOTION_HZ = 1000
MOTION_BATCH = 50
BANNER_KEY = "Super+F8"
# The banner shows for 3 s; re-arm before it expires so it stays up the whole window.
BANNER_PERIOD_S = 2.5
CONFIG = (
    "output {\n scale = 1.15\n}\n"
    f"keybinds {{\n {BANNER_KEY} = spawn stilra-bench-missing-program\n}}\n"
)


# Scenarios whose cost is loop pacing, not composition: run on the fake-clock KMS path.
PACED = ("callback-loop", "motion-1000hz", "kms-frames")
# Run only when `--scenarios` names them; they have no stored limits.
OPT_IN = (
    "scale2-shm-4mb-30hz",
    # Owner profile 20261209T201907Z F1: gates that kept Firefox's pixels (bench-texture-only).
    "scale2-argb-30hz",
    "scale2-static-30hz",
    "scale2-argb-static-30hz",
    "scale2-argb-same-30hz",
    "scale2-argb-line-30hz",
    "scale2-argb-same-idle",
)


def udmabuf_available():
    return os.access("/dev/udmabuf", os.R_OK | os.W_OK)


class Load:
    """Clients of one scenario and the periodic work that drives them."""

    def __init__(self, session):
        self.session = session
        self.tasks = []
        self.counts = {"commits": 0, "cycles": 0, "motion": 0, "banners": 0}
        self.loops = []
        # Step clients (`shm_toplevel`), for a driver that commits outside `run`.
        self.clients = []

    def every(self, period, work):
        self.tasks.append([period, 0.0, work])

    def cycles(self):
        """Callback-loop cycles reported so far, summed over loop clients."""
        total = 0

        for client in self.loops:
            os.set_blocking(client.stdout.fileno(), False)
            text = (client.stdout.read() or b"").decode()
            # A read can end mid-line; a cut number is only ever smaller, so `max` holds.
            client.last = max([client.last] + [int(n) for n in re.findall(r"cycles (\d+)", text)])
            total += client.last

        return total

    def run(self, seconds):
        start = time.monotonic()
        cycles = self.cycles()

        for task in self.tasks:
            task[1] = start

        while (now := time.monotonic()) < start + seconds:
            due = min(self.tasks, key=lambda task: task[1], default=None)

            if due is None or due[1] > now:
                wake = start + seconds if due is None else min(due[1], start + seconds)
                time.sleep(max(0.0, wake - now))
                continue

            due[2]()
            due[1] = max(due[1] + due[0], time.monotonic() - due[0])

        self.counts["cycles"] = self.cycles() - cycles


def shm_toplevel(load, rate, size=SHM_SIZE, *, damage="full", alpha=False):
    """Firefox-like scale-2 SHM toplevel committing full damage `rate` times a second.

    `alpha` makes the buffer ARGB8888 with a translucent shadow margin, as Firefox and
    Thunderbird commit; `damage="full-static"` claims full damage while one strip changes.
    """
    client = load.session.process(
        [BIN / "wm-bench", "surface", "step"],
        env={
            "WM_BENCH_SIZE": size,
            "WM_BENCH_BUFFER_SCALE": "2",
            "WM_BENCH_DAMAGE": damage,
            "WM_BENCH_CONTENT": "video",
            "WM_BENCH_SHADOW": "1" if alpha else "0",
        },
        stdin=sp.PIPE,
        stdout=sp.PIPE,
    )
    line(client.stdout, b"^shown")
    load.clients.append(client)

    def commit():
        client.stdin.write(b"next\n")
        client.stdin.flush()
        line(client.stdout, b"^shown")
        load.counts["commits"] += 1

    load.every(1 / rate, commit)


def callback_loop(load):
    client = load.session.process(
        [BIN / "wm-bench", "surface", "callback-loop"],
        env={"WM_BENCH_SIZE": "1600x1000"},
        stdout=sp.PIPE,
    )
    line(client.stdout, b"^cycles 1")
    client.last = 1
    load.loops.append(client)


def dmabuf_sub(load):
    """Animating udmabuf subsurface under a udmabuf parent: every frame samples dmabufs."""
    client = load.session.process(
        [BIN / "wm-bench", "surface", "subsurface-frames", "desync"],
        env={"WM_BENCH_SIZE": "1280x720", "WM_BENCH_BUFFER": "udmabuf"},
        stdout=sp.PIPE,
    )
    line(client.stdout, b"^sub-callback")
    # Drain the per-callback lines so the client never blocks on a full pipe.
    os.set_blocking(client.stdout.fileno(), False)
    load.every(0.2, lambda: client.stdout.read())


def motion(load):
    """1000 Hz pointer motion over a still window, paced by wm-bench's own sleeps."""
    load.session.process([BIN / "wm-bench", "surface", "still"], env={"WM_BENCH_SIZE": "800x600"})
    pointer = load.session.process([BIN / "wm-bench", "pointer"], stdin=sp.PIPE, stdout=sp.DEVNULL)
    state = {"x": 400}

    def batch():
        lines = []

        for _ in range(MOTION_BATCH):
            state["x"] = 400 + (state["x"] - 400 + 3) % 2400
            lines.append(f"move {state['x']} 500\nsleep {1000 // MOTION_HZ}\n")

        pointer.stdin.write("".join(lines).encode())
        pointer.stdin.flush()
        load.counts["motion"] += MOTION_BATCH

    load.every(MOTION_BATCH / MOTION_HZ, batch)


def animate(load):
    """An animating scale-1 SHM window: the `banner` scenario without the banner (control)."""
    load.session.process(
        [BIN / "wm-bench", "surface", "animate"],
        env={"WM_BENCH_SIZE": "1280x720", "WM_BENCH_CONTENT": "video"},
    )


def banner(load):
    """Keep the shortcut banner up over an animating SHM window, so frames stay composed."""
    animate(load)

    def show():
        load.session.send(BANNER_KEY)
        load.counts["banners"] += 1

    show()
    load.every(BANNER_PERIOD_S, show)


def desktop(load):
    shm_toplevel(load, 30)
    callback_loop(load)

    if udmabuf_available():
        dmabuf_sub(load)

    motion(load)
    banner(load)


SCENARIOS = {
    "scale2-shm-2hz": lambda load: shm_toplevel(load, 2),
    "scale2-shm-30hz": lambda load: shm_toplevel(load, 30),
    "scale2-shm-4mb-30hz": lambda load: shm_toplevel(load, 30, SHM_SMALL),
    "scale2-argb-30hz": lambda load: shm_toplevel(load, 30, alpha=True),
    "scale2-static-30hz": lambda load: shm_toplevel(load, 30, damage="full-static"),
    "scale2-argb-static-30hz": lambda load: shm_toplevel(
        load, 30, damage="full-static", alpha=True
    ),
    "scale2-argb-same-30hz": lambda load: shm_toplevel(load, 30, damage="full-same", alpha=True),
    "scale2-argb-line-30hz": lambda load: shm_toplevel(load, 30, damage="line", alpha=True),
    # An idle repaint every 4 s: longer than the wm keeps a staging spare.
    "scale2-argb-same-idle": lambda load: shm_toplevel(load, 0.25, damage="full-same", alpha=True),
    "callback-loop": callback_loop,
    "dmabuf-sampled": dmabuf_sub,
    "motion-1000hz": motion,
    "animate": animate,
    "kms-frames": animate,
    "banner": banner,
    "desktop": desktop,
}


def skipped(name):
    """Reason a scenario cannot run on this machine, or None."""
    if name == "dmabuf-sampled" and not udmabuf_available():
        return "no /dev/udmabuf"

    return None


def start(name, session):
    load = Load(session)
    SCENARIOS[name](load)

    return load
