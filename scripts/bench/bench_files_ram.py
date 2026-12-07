"""Pair Files thumbnail residency, worker time and screenshot pixels."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory
import zlib

from bench_ram import SIZES, RENDERERS
from bench_deadline import scenario_deadline
from bench_files_thumbnails import sample_png
from bench_paths import SCRIPTS
from bench_proc_memory import process_peak, snapshot
from bench_stats import counters, stats
from files_app_flow import CONFIG
from flow_session import line, session

sys.path.insert(0, str(SCRIPTS.parent / "libs/support/profile"))
from stilra_profile.session import Session


def alpha_png(alpha=192):
    """Make an irregular PNG with nontrivial premultiplication."""
    width, height = 337, 169

    def chunk(tag, data):
        body = tag + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    rows = (
        bytes(channel for x in range(width) for channel in (x % 256, y, (x + y) % 256, alpha))
        for y in range(height)
    )
    data = b"".join(b"\0" + row for row in rows)

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(data))
        + chunk(b"IEND", b"")
    )


def tile_bytes(server, app):
    endpoint = server.components()[app.pid]

    with TemporaryDirectory() as dump:
        server.request(f"dump {dump}", endpoint)
        trace = json.loads(next(Path(dump).glob(f"*-{app.pid}.trace.json")).read_text())

    hits = [row for row in trace["traceEvents"] if row["name"] == "memory:Thumbnail cache"]

    return hits[-1]["args"]["value"] if hits else 0


def settle(app, *, fill=False):
    events = rb"files-(thumbnail(?: hit=|s-(?:filled|flushed))|frame |idle timers=0\b)"
    samples, paints = [], []
    elapsed = None
    flushed = False

    while True:
        message = line(app.stderr, events)

        if message.startswith(b"files-thumbnails-filled"):
            elapsed = int(message.split(b"ns=")[1])
        elif message.startswith(b"files-thumbnails-flushed") and elapsed is not None:
            flushed = True
        elif message.startswith(b"files-thumbnail hit="):
            samples.append(int(message.split(b"ns=")[1]))
        elif message.startswith(b"files-frame "):
            paints.append(int(message.split(b"ns=")[1]))
        elif message.startswith(b"files-idle") and (not fill or flushed):
            return dict(fill_ns=elapsed, worker_ns=stats(samples), paint_ns=stats(paints))


def measure(binaries, renderer, size):
    # Keep the real Files client and wl_shm frames on a private compositor.
    with session("--size", size, "--renderer", renderer, wm=binaries / "wm") as display:
        photos = display.path / "photos"
        photos.mkdir()
        image = sample_png()
        translucent = alpha_png()

        for index in range(768):
            path = photos / f"{index:04}.png"

            path.write_bytes(translucent if index % 16 == 1 else image)
            # Details renders file modification dates in the captured crop.
            os.utime(path, (1_704_067_200, 1_704_067_200))

        environment = dict(display.env, PATH=f"{binaries}:{os.environ['PATH']}")
        config = display.path / "files-config"
        config.write_text(CONFIG + "files {\n view = details\n}\n")
        app = display.process(
            [binaries / "files", "--config", config, photos],
            env=environment
            | {
                "WM_FILES_TRACE": "1",
                "STILRA_PROFILE": "1",
                "STILRA_PROFILE_RING_MIB": "4",
            },
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        server = Session(environment)
        width, height = map(int, size.split("x"))
        rows = {}

        processes = {"files": app.pid, "wm": display.wm.pid}

        def capture(name, *keys, fill=False, pixels=True, listed=False):
            before = {name: counters(pid) for name, pid in processes.items()}
            subprocess.run([binaries / "wm-bench", "key", *keys], env=environment, check=True)

            if listed:
                line(app.stderr, b"files-listed")

            timings = settle(app, fill=fill)
            activity = {}

            for process, pid in processes.items():
                after = counters(pid)
                activity[process] = {
                    "cpu_ns": after.cpu_ns - before[process].cpu_ns,
                    "voluntary_switches": (
                        after.voluntary_switches - before[process].voluntary_switches
                    ),
                }

            (memory,) = snapshot([app.pid], {"files"})
            memory["cache_bytes"] = tile_bytes(server, app)

            if pixels:
                frame = display.frame().crop(243, 57, width - 255, height - 108)
                memory["frame"] = hashlib.sha256(frame.data).hexdigest()

            rows[name] = memory | timings | {"activity": activity}

        line(app.stderr, b"files-listed")

        with process_peak(app.pid) as peak:
            capture("details", "Super+f", fill=True)
            capture("grid", "Ctrl+2", fill=True)
            capture("zoom", "Ctrl+=", fill=True)
            capture("details-return", "Ctrl+1", fill=True)
            capture("teardown", "Alt+Up", listed=True, pixels=False)

        profile = {}

        if display.capture is not None:
            display.capture.finish()
            directory = display.capture.directory
            report = json.loads((directory / "report.json").read_text())
            profile = {
                "capture": directory.name,
                "frame_coverage": report["coverage"]["frames"],
                "frame_misses": report["frame_misses"],
            }

        app.terminate()
        app.wait(timeout=10)
        assert not snapshot([app.pid], {"files"})
        return dict(rows=rows, peak=peak) | profile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--size", choices=SIZES, action="append")
    parser.add_argument("--renderer", choices=RENDERERS, action="append")
    parser.add_argument("--pairs", type=int, default=8, choices=range(1, 101))
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    versions = [("base", args.base.resolve()), ("candidate", args.candidate.resolve())]

    with args.output.open("x") as output:
        for pair in range(1, args.pairs + 1):
            for size in args.size or SIZES:
                for renderer in args.renderer or RENDERERS:
                    frames = {}

                    for version, path in versions[:: 1 if pair % 2 else -1]:
                        row = dict(pair=pair, size=size, renderer=renderer, version=version)
                        print(row, flush=True)

                        with scenario_deadline(35, label="Files thumbnail RAM"):
                            row.update(measure(path, renderer, size))

                        output.write(json.dumps(row) + "\n")
                        output.flush()
                        frames[version] = {
                            stage: phase["frame"]
                            for stage, phase in row["rows"].items()
                            if "frame" in phase
                        }

                    assert frames["base"] == frames["candidate"], (pair, size, renderer, frames)


if __name__ == "__main__":
    main()
