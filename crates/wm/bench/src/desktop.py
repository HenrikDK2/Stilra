"""Private headless workloads for the desktop cost ranking."""

import os
from pathlib import Path
import subprocess as sp
import tempfile

import bench_session as bench
from bench_drag import grab_target, sweep
from bench_session import CLOCK, WARMUP, receive, session, stats

SCENARIOS = []
EFFECTS = "window {\n opacity = 80%\n blur = 20\n}\n"


def scenario(fn):
    SCENARIOS.append((fn, False))
    return fn


def hdr_scenario(fn):
    SCENARIOS.append((fn, True))
    return fn


def events(s):
    s.finish()
    for line in (s.path / "trace").read_text().splitlines():
        stamp, name, arg = line.split(maxsplit=2)
        yield int(stamp), name, arg


def measure(binary, quick):
    os.environ["WM_BENCH_EXE"] = str(binary)
    os.environ["WM_BENCH_COMPOSE"] = "1"
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "config"
        os.environ["WM_BENCH_CONFIG"] = str(path)
        for size in ("1920x1080", "5120x1440"):
            bench.SIZE = size
            for effects in ("off", "on"):
                for fn, hdr in SCENARIOS:
                    if hdr and effects != "off":
                        continue
                    for run in range(1, 4):
                        path.write_text(EFFECTS if effects == "on" else "")
                        try:
                            values = fn(8 if quick else 100)
                        except Exception as error:
                            error.add_note(f"{fn.__name__}, {size}, effects {effects}, run {run}")
                            raise
                        for operation, samples in values.items():
                            if not samples or min(samples) < 0:
                                raise ValueError(f"invalid samples: {operation}")
                            yield dict(
                                operation=operation,
                                size=size,
                                effects=effects,
                                run=run,
                                **({"hdr": "on"} if hdr else {}),
                                **stats(samples),
                            )


@scenario
def keys(n):
    with session() as s:
        client = s.process([s.bench, "surface", "keys"], stdout=sp.PIPE)
        receive(client, "enter")
        samples = []
        for _ in range(n + WARMUP):
            sent = s.send("a")
            event, timestamp = receive(client).split()
            if event != "key":
                raise ValueError(event)
            samples.append(int(timestamp) - sent)
        s.finish()
    return {"Key press": samples[WARMUP:]}


def pointer(n, button=None, scenario=None):
    with session(trace=True) as s:
        x, y = grab_target(s, bench.SIZE, scenario)
        client = s.process([s.bench, "pointer"], stdin=sp.PIPE, stdout=sp.PIPE)
        receive(client, "ready")

        def command(line):
            client.stdin.write((line + "\n").encode())
            return int(receive(client))

        if button:
            command(f"drag {button} {x} {y}")
        # Bring the stock resize edge (including borders) inside the output.
        offset = -8 if button == "right" and scenario is None else 1
        spans = []
        for pos in sweep(x + offset, int(bench.SIZE.split("x")[0]), n + WARMUP):
            start = command(f"move {pos} {y}")
            spans.append((start, CLOCK()))
        if button:
            command(f"button {button} up")
        trace = list(events(s))
    if button:
        return [
            next(t for t, name, _ in trace if name == "frame" and a <= t <= b) - a
            for a, b in spans[WARMUP:]
        ]
    return [b - a for a, b in spans[WARMUP:]]


@scenario
def motion(n):
    return {"Pointer motion": pointer(n)}


@scenario
def drag(n):
    return {"Float drag": pointer(n, "left")}


@scenario
def drag_over_tile(n):
    return {"Float drag over tile": pointer(n, "left", "drag-over-tile")}


@scenario
def resize(n):
    return {"Float resize": pointer(n, "right")}


@scenario
def resize_visible_edge(n):
    return {"Float resize at visible edge": pointer(n, "right", "resize-visible-edge")}


@scenario
def workspace(n):
    with session(trace=True) as s:
        first = s.surface()
        s.send("Super+2")
        receive(first, "leave")
        second = s.surface()
        spans = []
        for i in range(n + WARMUP):
            client, key = (second, "Super+2") if i % 2 else (first, "Super+1")
            start = s.send(key)
            receive(client, "enter")
            spans.append(start)
        trace = list(events(s))
    return {"Workspace switch": frames(trace, spans)}


def frames(trace, starts, end=None):
    samples = []
    for a, b in zip(starts, starts[1:] + [trace[-1][0] + 1 if end is None else end]):
        samples.append(next(t for t, event, _ in trace if a <= t < b and event == "frame") - a)
    return samples[WARMUP:]


@scenario
def lifecycle(n):
    with session(trace=True) as s:
        anchor = s.surface()
        maps, unmaps = [], []
        for _ in range(n + WARMUP):
            client = s.surface()
            receive(anchor, "leave")
            unmaps.append(CLOCK())
            client.terminate()
            client.wait(timeout=bench.TIMEOUT)
            receive(anchor, "enter")
            maps.append(CLOCK())
        trace = list(events(s))
    mapped, unmapped = [], []
    for i in range(WARMUP, len(maps)):
        begin = next(t for t, event, _ in trace if maps[i - 1] <= t < unmaps[i] and event == "map")
        mapped.append(
            next(t for t, event, _ in trace if begin <= t < unmaps[i] and event == "frame") - begin
        )
        unmapped.append(
            next(t for t, event, _ in trace if unmaps[i] <= t <= maps[i] and event == "frame")
            - unmaps[i]
        )
    return {"Window map": mapped, "Window unmap": unmapped}


def saves(n, autostart=False):
    path = Path(os.environ["WM_BENCH_CONFIG"])
    base = path.read_text()
    with session(trace=True, messages=True) as s:
        s.surface()
        starts = []
        for i in range(n + WARMUP):
            text = base + f"gaps {{\n outer = {i % 2}\n}}\n"
            if autostart:
                text += f'app bench{i} {{\n start = /bin/sh -c "echo started >&2"\n}}\n'
            staged = path.with_suffix(".new")
            staged.write_text(text)
            starts.append(CLOCK())
            staged.replace(path)
            receive(s.wm, "config ok")
            if autostart:
                receive(s.wm, "started")
        trace = list(events(s))
    applied = [t for t, name, arg in trace if (name, arg) == ("config", "ok")]
    if len(applied) != len(starts):
        raise ValueError("config acknowledgement count")
    return [b - a for a, b in zip(starts, applied)][WARMUP:], trace, applied


@scenario
def reload_config(n):
    samples, _, _ = saves(n)
    return {"Config reload": samples}


@scenario
def autostart(n):
    _, trace, applied = saves(n, autostart=True)
    launched = [t for t, name, _ in trace if name == "autostart"]
    samples = [b - a for a, b in zip(applied, launched, strict=True)]
    return {"Autostart": samples[WARMUP:]}


def commit_frames(n, hdr=False, pq=False, measure_cpu=False):
    with session(trace=n + WARMUP, hdr=hdr) as s:
        if pq:
            helper = os.environ.get("WM_BENCH_FLOW_CLIENT", s.bench.parent / "examples/flow-client")
            command = [helper, "color-patch-bench"]
        else:
            command = [s.bench, "surface", "commits"]
        client = s.process(command, stdout=sp.PIPE)
        starts = []
        while len(starts) < n + WARMUP + 1:
            line = receive(client)
            if line.startswith("commit "):
                starts.append(int(line.split()[1]))
                if measure_cpu and len(starts) == WARMUP + 1:
                    before = bench.cpu_time(s.wm.pid)
        cpu = (bench.cpu_time(s.wm.pid) - before) / n if measure_cpu else None
        trace = list(events(s))
    return frames(trace, starts[:-1], end=starts[-1]), cpu


@scenario
def client_frames(n):
    return {"Client commit/frame": commit_frames(n)[0]}


@hdr_scenario
def client_frames_hdr_sdr(n):
    return {"Client commit/frame": commit_frames(n, hdr=True)[0]}


@hdr_scenario
def client_frames_hdr_pq(n):
    return {"Client commit/frame (PQ)": commit_frames(n, hdr=True, pq=True)[0]}


@scenario
def wallpaper(n):
    import re
    import signal

    with session(wallpaper=False) as s:
        folder = s.path / "slides"
        folder.mkdir()
        for i in range(2):
            if os.environ.get("WM_BENCH_WALLPAPER") != "synthetic-solid":
                sp.run(
                    [s.bench, "wallpaper", bench.SIZE, str(29 + i), folder / f"{i}.ppm"], check=True
                )
                continue
            (folder / f"{i}.ppm").write_bytes(b"P6\n1 1\n255\n" + bytes([i * 140, 50, 80]))
        p = s.process(
            [
                "env",
                "WAYLAND_DEBUG=client",
                s.bench.with_name("wallpaper"),
                "-i",
                folder,
                "--order",
                "sorted",
                "--interval",
                "10ms",
                "--duration",
                "60s",
                "--transition",
                "fade",
            ],
            stderr=sp.STDOUT,
            stdout=sp.PIPE,
        )
        samples = []
        callback = None
        start = None
        deadline = CLOCK() + 120_000_000_000
        while len(samples) < n + WARMUP:
            remaining = (deadline - CLOCK()) / 1e9
            if remaining <= 0:
                raise TimeoutError("wallpaper transition did not produce enough frames")
            line = receive(p, timeout=min(remaining, bench.TIMEOUT))
            match = re.match(r"\[\s*([\d.]+)\]", line)
            if not match:
                continue
            stamp = float(match[1])
            request = re.search(r"\.frame\((?:new id )?wl_callback[#@](\d+)", line)
            if request:
                callback = request[1]
            if callback and re.search(rf"wl_callback[#@]{callback}\.done", line):
                start = stamp
            if start is not None and ".commit()" in line:
                samples.append(round((stamp - start) * 1e6))
                start = None
        p.send_signal(signal.SIGTERM)
        p.wait(timeout=bench.TIMEOUT)
        s.finish()
    return {"Wallpaper transition frame": samples[WARMUP:]}
