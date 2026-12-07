"""Pair settled slideshow residency and first-rotation work in headless sessions."""

import argparse
import json
import os
from pathlib import Path
import re
import select
import signal
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "packages/wm/wm-bench/src"))
sys.path.insert(0, str(ROOT / "libs/support/profile"))
sys.path.insert(0, str(ROOT / "scripts/lib"))

import bench_session as bench
from bench_deadline import scenario_deadline
from bench_proc_memory import process_peak, resident
from bench_stats import counters, fields
from desktop_wallpaper import FRAME_REQUEST_PATTERN, TIMESTAMP_PATTERN, write_slides
from stilra_profile.session import Session


def first_frame(client):
    while True:
        line = bench.receive(client)

        if ".attach(wl_buffer" in line:
            return time.monotonic_ns()


def measure_frames(client):
    commits = []
    callback = None
    done = None
    costs = []

    while len(commits) < 36:
        line = bench.receive(client)
        stamp = re.match(TIMESTAMP_PATTERN, line)

        if not stamp:
            continue

        stamp_ns = round(float(stamp[1]) * 1_000_000)
        request = re.search(FRAME_REQUEST_PATTERN, line)

        if request:
            callback = request[1]

        if callback and re.search(rf"wl_callback[#@]{callback}\.done", line):
            done = stamp_ns

        if done is not None and ".commit()" in line:
            commits.append(stamp_ns)
            costs.append(stamp_ns - done)
            done = None

    intervals = [second - first for first, second in zip(commits, commits[1:])]

    return dict(frame=bench.stats(costs), interval=bench.stats(intervals))


def measure(binaries, jpeg):
    with bench.session(wallpaper=False) as session:
        slides = session.path / "slides"
        write_slides(session, slides)

        if jpeg:
            for image in slides.glob("*.ppm"):
                subprocess.run(
                    ["cjpeg", "-quality", "90", "-outfile", image.with_suffix(".jpg"), image],
                    check=True,
                )
                image.unlink()

        start = time.monotonic_ns()
        client = session.process(
            [
                binaries / "wallpaper",
                "-i",
                slides,
                "--order",
                "sorted",
                "--interval",
                "2s",
                "--duration",
                "3s",
                "--transition",
                "fade",
            ],
            env=session.env
            | {
                "WAYLAND_DEBUG": "client",
                "STILRA_PROFILE": "1",
                "STILRA_PROFILE_RING_MIB": "1",
                "WM_WALLPAPER_MEASURE": "1",
            },
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        mapped = first_frame(client)
        deadline = time.monotonic() + 0.25

        while (remaining := deadline - time.monotonic()) > 0:
            if not select.select([client.stdout], [], [], remaining)[0]:
                break

            bench.receive(client)

        settled = resident(fields(Path(f"/proc/{client.pid}/smaps_rollup")))
        parked = counters(client.pid)

        with process_peak(client.pid) as peak:
            timings = measure_frames(client)

        running = counters(client.pid)
        profile = Session(session.env)
        profile.request(f"dump {session.path}", profile.components()[client.pid])
        trace = json.loads(next(session.path.glob(f"*-{client.pid}.trace.json")).read_text())
        prepare = [
            round(event["dur"] * 1000)
            for event in trace["traceEvents"]
            if event["ph"] == "X" and event["name"] == "service:wallpaper-prepare"
        ]
        assert len(prepare) == 2, prepare
        client.send_signal(signal.SIGTERM)
        assert client.wait(timeout=bench.TIMEOUT) == 0
        session.finish()
        return dict(
            settled=settled,
            peak=peak,
            first_attach_ns=mapped - start,
            prepare_ns=prepare,
            rotation_cpu_ns=running.cpu_ns - parked.cpu_ns,
            rotation_switches=running.voluntary_switches - parked.voluntary_switches,
            **timings,
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--pairs", type=int, default=8, choices=range(1, 101))
    parser.add_argument("--jpeg", action="store_true", help="encode the seeded photos as JPEG")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    versions = [("base", args.base.resolve()), ("candidate", args.candidate.resolve())]
    os.environ["WM_BENCH_EXE"] = str(versions[0][1] / "wm-bench")

    with args.output.open("x") as output:
        for pair in range(1, args.pairs + 1):
            for size in ("1920x1080", "5120x1440"):
                bench.SIZE = size

                for renderer in ("software", "vulkan"):
                    os.environ["WM_BENCH_RENDERER"] = renderer

                    for version, binaries in versions[:: 1 if pair % 2 else -1]:
                        row = dict(
                            pair=pair,
                            size=size,
                            renderer=renderer,
                            version=version,
                            image_format="jpeg" if args.jpeg else "ppm",
                        )
                        print(row, file=sys.stderr, flush=True)

                        with scenario_deadline(30, label="wallpaper rotation"):
                            output.write(json.dumps(row | measure(binaries, args.jpeg)) + "\n")

                        output.flush()


if __name__ == "__main__":
    main()
