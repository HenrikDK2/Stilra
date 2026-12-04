"""Measure compositor motion-to-frame latency through a held pointer grab."""

import random
from pathlib import Path
import subprocess as sp
from bench_session import CLOCK, WARMUP, cpu_time, receive, session, stats


GRAB_SCENARIOS = ("drag", "drag-over-tile", "resize-visible-edge")


def sweep(start, width, count):
    rng = random.Random(17)
    position = start
    direction = 1
    lower_bound = max(0, start - width // 5)
    upper_bound = min(width - 1, start + width // 5)
    for index in range(count):
        # Briefly retrace part of each sweep, as when adjusting a window edge.
        if index % 19 in (9, 12):
            direction *= -1
        step = rng.randint(1, 12)
        if not lower_bound <= position + step * direction <= upper_bound:
            direction *= -1
        position = max(lower_bound, min(upper_bound, position + step * direction))
        yield position


def grab_target(s, size, scenario):
    layered = scenario in ("drag-over-tile", "resize-visible-edge")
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


def drag_latency(iterations, load, size, scenario="drag", all_threads=False):
    from bisect import bisect_left

    with session(trace=iterations + WARMUP) as s:
        if load:
            s.workers()
        x, y = grab_target(s, size, scenario)
        pointer = s.process([s.bench, "pointer"], stdin=sp.PIPE, stdout=sp.PIPE)
        receive(pointer, "ready")

        def command(line):
            pointer.stdin.write((line + "\n").encode())
            return int(receive(pointer))

        button = "right" if scenario == "resize-visible-edge" else "left"
        command(f"drag {button} {x} {y}")
        cpu_file = Path(f"/proc/{s.wm.pid}/schedstat")

        def runtime():
            return cpu_time(s.wm.pid) if all_threads else int(cpu_file.read_text().split()[0])

        intervals = []
        for i, pos in enumerate(sweep(x, int(size.split("x")[0]), iterations + WARMUP)):
            if i == WARMUP:
                before = runtime()
            sent = command(f"move {pos} {y}")
            if i >= WARMUP:
                intervals.append((sent, CLOCK()))
        cpu = runtime() - before
        command(f"button {button} up")
        s.finish()

        frames = []
        for line in (s.path / "trace").read_text().splitlines():
            timestamp, event, _ = line.split()
            if event == "frame":
                frames.append(int(timestamp))
        samples = []
        for sent, completed in intervals:
            index = bisect_left(frames, sent)
            if index < len(frames) and frames[index] <= completed:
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
