"""Measure compositor motion-to-frame latency through a held pointer grab."""
from pathlib import Path
import subprocess as sp
from bench_session import CLOCK, WARMUP, receive, session, stats


GRAB_SCENARIOS = ("drag", "drag-over-tile", "resize-visible-edge")


def grab_target(s, size, scenario):
    s.surface()
    width, height = map(int, size.split("x"))
    if scenario in ("drag-over-tile", "resize-visible-edge"):
        s.env["WM_BENCH_SIZE"] = f"{width // 2}x{height // 2}"
        s.surface()
        s.env["WM_BENCH_SIZE"] = size
        s.send("Super+t")
    return width // 2, height // 2


def drag_latency(iterations, load, size, scenario="drag"):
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
        intervals = []
        for i in range(iterations + WARMUP):
            if i == WARMUP:
                before = int(cpu_file.read_text().split()[0])
            sent = command(f"move {x + 1 + i % 2} {y}")
            if i >= WARMUP:
                intervals.append((sent, CLOCK()))
        cpu = int(cpu_file.read_text().split()[0]) - before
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
