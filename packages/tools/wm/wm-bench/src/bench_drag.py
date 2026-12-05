"""Measure compositor motion-to-frame latency through a held pointer grab."""

from bisect import bisect_left
import random
from pathlib import Path
import subprocess as sp
import time
from bench_session import CLOCK, WARMUP, cpu_time, receive, session, stats

# Gap between injected motions: one 120 Hz frame period.
MOTION_PERIOD_SECONDS = 1 / 120

GRAB_SCENARIOS = ("drag", "drag-over-tile", "drag-tile-preview", "resize-visible-edge")
# Scenarios where a tiled window sits under the dragged floating one.
LAYERED_SCENARIOS = ("drag-over-tile", "drag-tile-preview", "resize-visible-edge")
SWEEP_SEED = 17
# The sweep stays within this fraction (1/n) of the output width around its start.
SWEEP_RANGE_DIVISOR = 5
MAX_STEP_PIXELS = 12
# Positions within each 19-step period at which the sweep reverses direction.
RETRACE_PERIOD = 19
RETRACE_STEPS = (9, 12)


def sweep(start, width, count):
    """Yield `count` pointer x positions: a bounded random walk with brief retraces."""
    rng = random.Random(SWEEP_SEED)
    position = start
    direction = 1
    lower_bound = max(0, start - width // SWEEP_RANGE_DIVISOR)
    upper_bound = min(width - 1, start + width // SWEEP_RANGE_DIVISOR)

    for index in range(count):
        # Briefly retrace part of each sweep, as when adjusting a window edge.
        if index % RETRACE_PERIOD in RETRACE_STEPS:
            direction *= -1

        step = rng.randint(1, MAX_STEP_PIXELS)

        if not lower_bound <= position + step * direction <= upper_bound:
            direction *= -1

        position = max(lower_bound, min(upper_bound, position + step * direction))
        yield position


def grab_target(s, size, scenario):
    """Open the windows a grab scenario needs; return the pointer grab point (x, y)."""
    layered = scenario in LAYERED_SCENARIOS

    if layered:
        s.surface(animate=True, content="terminal", damage="line")
    else:
        s.surface(content="browser")

    width, height = map(int, size.split("x"))

    if layered:
        s.env["WM_BENCH_SIZE"] = f"{width // 2}x{height // 2}"
        s.surface(content="browser")
        s.env["WM_BENCH_SIZE"] = size
        s.send("Super+t")

    return width // 2, height // 2


class PointerClient:
    """Line protocol to the bench `pointer` child; every command returns a timestamp."""

    def __init__(self, session_):
        self.process = session_.process([session_.bench, "pointer"], stdin=sp.PIPE, stdout=sp.PIPE)
        receive(self.process, "ready")

    def command(self, line):
        """Send one command; return the injection timestamp in nanoseconds."""
        self.process.stdin.write((line + "\n").encode())
        return int(receive(self.process))


def frame_stamps(trace_text):
    """Timestamps of every `frame` event in a compositor trace."""
    frames = []

    for line in trace_text.splitlines():
        timestamp, event, _ = line.split(maxsplit=2)

        if event == "frame":
            frames.append(int(timestamp))

    return frames


def drag_latency(iterations, load, size, scenario="drag", all_threads=False, smoke=False):
    """Time pointer motion to the next frame while a button grab is held."""
    warmup = 0 if smoke else WARMUP

    with session(trace=iterations + warmup) as s:
        if load:
            s.workers()

        x, y = grab_target(s, size, scenario)
        pointer = PointerClient(s)
        button = "right" if scenario == "resize-visible-edge" else "left"
        pointer.command(f"drag {button} {x} {y}")

        if scenario == "drag-tile-preview":
            pointer.command("key 42 down")
            pointer.command("key 42 up")

        cpu_file = Path(f"/proc/{s.wm.pid}/schedstat")

        def runtime():
            if all_threads:
                return cpu_time(s.wm.pid)

            return int(cpu_file.read_text().split()[0])

        intervals = []
        width = int(size.split("x")[0])

        for index, position in zip(
            s.trials(iterations, warmup), sweep(x, width, iterations + warmup)
        ):
            if index == warmup:
                before = runtime()

            # One motion per frame period, like a mouse; the sample is the
            # first frame after the motion.
            time.sleep(MOTION_PERIOD_SECONDS)
            sent = pointer.command(f"move {position} {y}")

            if index >= warmup:
                intervals.append(sent)

        cpu = runtime() - before
        # Let the last motion's frame happen before the session ends.
        s.mark("idle-gap")
        time.sleep(MOTION_PERIOD_SECONDS * 4)
        pointer.command(f"button {button} up")
        s.finish()

        trace = (s.path / "trace").read_text()

        if scenario == "drag-tile-preview" and " tile-drop " not in trace:
            raise AssertionError("preview drag did not tile the window")

        frames = frame_stamps(trace)
        samples = []

        for sent in intervals:
            index = bisect_left(frames, sent)

            if index < len(frames):
                samples.append(frames[index] - sent)

        missing = iterations - len(samples)
        return dict(
            scenario=scenario,
            size=size,
            requested=iterations,
            attempted=len(intervals),
            metrics_ns={"send_frame": stats(samples)},
            wm_cpu_ns_per_motion=cpu / iterations,
            failures={"missing_frame": missing} if missing else {},
            malformed_lines=0,
        )
