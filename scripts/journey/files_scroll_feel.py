"""Record Files scroll offsets frame by frame for a wheel burst and a touchpad fling."""

import os
import subprocess
import threading
import time
from pathlib import Path

import captures
from frame_pixels import Frame
from shell_cases import configuration

FRAME_LINE = b"files-frame "
SETTLE = 0.5
NOTCH = 72


class Offsets:
    """Offsets Files painted, with the time each frame line arrived."""

    def __init__(self, stream):
        self.frames = []
        self.listed = threading.Event()
        self.idle = threading.Event()
        threading.Thread(target=self.read, args=(stream,), daemon=True).start()

    def read(self, stream):
        for row in stream:
            if b"files-metadata n=400 " in row:
                self.listed.set()

            if row.rstrip() == b"files-idle timers=0" and self.listed.is_set():
                self.idle.set()
            elif row.startswith(FRAME_LINE):
                fields = dict(part.split(b"=", 1) for part in row.split() if b"=" in part)
                self.frames.append((time.monotonic(), int(fields[b"scroll"])))

    def settled(self, mark):
        """Wait for frames after `mark`, then until none arrived for `SETTLE` seconds."""
        deadline = time.monotonic() + 10

        while len(self.frames) <= mark:
            assert time.monotonic() < deadline, "no frame after the input"
            time.sleep(0.05)

        while time.monotonic() - self.frames[-1][0] < SETTLE:
            time.sleep(0.05)

    def since(self, mark):
        return self.frames[mark:]


class BlankRows:
    """Watches every frame the compositor shows for a band of the list left unpainted.

    Rows carry text, so a run of uniform pixel lines taller than `BAND` inside the name column
    is a stretch of rows that were committed before they were painted.
    """

    BAND = 90

    def __init__(self, desktop):
        self.desktop = desktop
        self.blank = []
        self.seen = 0
        self.running = threading.Event()
        self.thread = threading.Thread(target=self.watch, daemon=True)

    def __enter__(self):
        self.running.set()
        self.thread.start()

        return self

    def __exit__(self, *_):
        self.running.clear()
        self.thread.join(timeout=5)

    def watch(self):
        last = None

        while self.running.is_set():
            newest = max(self.desktop.frames.glob("*.ppm"), default=None)

            if newest is not None and newest != last:
                last = newest

                try:
                    self.check(Frame.parse(newest.read_bytes()), newest.name)
                except OSError:
                    continue

            time.sleep(0.004)

    def check(self, frame, name):
        self.seen += 1
        left, right = frame.width // 5, frame.width // 2
        run = longest = 0

        for y in range(frame.height * 18 // 100, frame.height - frame.height // 12):
            line = frame.row(y)[3 * left : 3 * right]
            run = run + 1 if line == line[:3] * (right - left) else 0
            longest = max(longest, run)

        if longest >= self.BAND:
            self.blank.append((name, longest))

    def assert_painted(self, label):
        assert self.seen >= 8, (label, "too few frames sampled", self.seen)
        assert not self.blank, (label, "frames presented with unpainted rows", self.blank[:5])


def shot(desktop, name):
    """Save the newest frame as a named capture, when this run writes captures."""
    captures.capture(desktop, name)


def gaps(frames):
    return [later[0] - earlier[0] for earlier, later in zip(frames, frames[1:], strict=False)]


def report(name, frames):
    scrolls = [scroll for _, scroll in frames]
    steps = [b - a for a, b in zip(scrolls, scrolls[1:], strict=False)]
    pace = gaps(frames)
    line = (
        f"sc1 {name}: frames={len(frames)} start={scrolls[0]} end={scrolls[-1]}"
        f" max_step={max(steps, default=0)} max_gap_ms={max(pace, default=0) * 1000:.1f}"
        f" median_gap_ms={sorted(pace)[len(pace) // 2] * 1000 if pace else 0:.1f}"
    )
    print(line, flush=True)

    if directory := os.environ.get(captures.DIRECTORY):
        with open(Path(directory) / "scroll-feel-trace.csv", "a", encoding="utf-8") as file:
            file.write(f"# {line}\n")
            file.writelines(
                f"{name},{stamp - frames[0][0]:.4f},{scroll}\n" for stamp, scroll in frames
            )


def scroll_feel(desktop, folder, config):
    """Both the integer-scale retained path and the fractional-scale redraw path."""
    desktop.step("scroll a long Files list with a wheel burst and a touchpad fling")
    folder.mkdir()

    for index in range(400):
        (folder / f"feel-item-{index:03}.txt").touch()

    for scale in (1, 1.15):
        feel_at(desktop, folder, config, scale)


def feel_at(desktop, folder, config, scale):
    desktop.step(f"scroll at output scale {scale}")
    env = desktop.env | {"WM_FILES_TRACE": "1"}
    env.pop("WM_TEST_ANIMATIONS", None)
    argv = ["files", "--config", str(config), str(folder)]
    rows = BlankRows(desktop)

    with (
        configuration(desktop, f"\noutput WM-1 {{\n scale = {scale}\n}}\n"),
        subprocess.Popen(argv, env=env, stderr=subprocess.PIPE) as process,
    ):
        try:
            offsets = Offsets(process.stderr)
            assert offsets.idle.wait(30), "Files never went idle"
            desktop.pointer("move 560 360", "move 600 390")
            time.sleep(0.5)
            rows.__enter__()

            # Eight notches 40 ms apart: the flywheel must carry past eight plain notches.
            mark = len(offsets.frames)
            shot(desktop, "scroll-feel-rest")
            burst_input = threading.Thread(
                target=lambda: desktop.pointer(*["scroll down", "sleep 40"] * 8)
            )
            burst_input.start()

            for step in range(4):
                time.sleep(0.12)
                shot(desktop, f"scroll-feel-wheel-{step}")

            burst_input.join()
            offsets.settled(mark)
            shot(desktop, "scroll-feel-wheel-settled")
            burst = offsets.since(mark)
            report("wheel-burst", burst)
            scrolls = [scroll for _, scroll in burst]
            assert scrolls == sorted(scrolls), "wheel burst moved backwards"
            assert scrolls[-1] > 8 * NOTCH, ("no acceleration", scrolls[-1])
            assert scrolls[-1] <= 8 * NOTCH * 4, ("acceleration beyond the cap", scrolls[-1])
            assert len(burst) >= 10, "wheel burst did not animate over frames"
            assert max(gaps(burst)) < 0.1, "dropped frames during the burst"

            rows.assert_painted(f"scale {scale} wheel burst")

            # No frame after the scroll settled: an idle surface asks for nothing.
            quiet = len(offsets.frames)
            time.sleep(1.0)
            assert len(offsets.frames) == quiet, "frames after the animation settled"

            # Twelve 16 ms finger steps of 25 px, then lift: about 1500 px/s into a fling.
            start = offsets.frames[-1][1]
            mark = len(offsets.frames)
            moves = ["pan 25" if step % 2 == 0 else "sleep 16" for step in range(24)]
            desktop.pointer(*moves, "pan-end")
            offsets.settled(mark)
            fling = offsets.since(mark)
            report("touchpad-fling", fling)
            scrolls = [scroll for _, scroll in fling]
            assert scrolls == sorted(scrolls), "fling moved backwards"
            assert scrolls[0] - start <= 25 * 2, "fingers did not track one to one"

            if scale == 1:
                assert scrolls[-1] - start > 12 * 25 + 100, ("no fling", scrolls[-1] - start)

            quiet = len(offsets.frames)
            time.sleep(1.0)
            assert len(offsets.frames) == quiet, "frames after the fling settled"

            # No presented frame, during the burst or the fling, may show unpainted rows.
            rows.__exit__()
            rows.assert_painted(f"scale {scale}")
        finally:
            rows.running.clear()
            process.terminate()
            process.wait(timeout=10)
