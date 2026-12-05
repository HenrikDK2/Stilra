"""Cold and warm thumbnail fill on private, software-rendered outputs."""

import json
import struct
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from bench_stats import counters, pss, quantiles
from files_app_flow import CONFIG, files_session
from files_thumbnail_flow import thumbnail_fill
from flow_session import line

SIZES = ("1920x1080", "5120x1440")
COUNT = 48
IDLE_SECONDS = 0.2
PNG = Path(__file__).resolve().parents[2] / "docs/design/files/grid.png"


def flat_jpeg(width, height):
    """Baseline grayscale with zero DC deltas and AC end-of-block codes."""

    def segment(marker, data):
        return bytes((255, marker)) + struct.pack(">H", len(data) + 2) + data

    huffman = bytes((1, *([0] * 16)))
    blocks = ((width + 7) // 8) * ((height + 7) // 8)
    bits = blocks * 2
    data = bytes(bits // 8)

    if bits % 8:
        data += bytes(((1 << (8 - bits % 8)) - 1,))

    return (
        b"\xff\xd8"
        + segment(0xDB, b"\0" + b"\x01" * 64)
        + segment(0xC0, struct.pack(">BHHBBBB", 8, height, width, 1, 1, 0x11, 0))
        + segment(0xC4, b"\0" + huffman + b"\x10" + huffman)
        + segment(0xDA, b"\x01\x01\0\0\x3f\0")
        + data
        + b"\xff\xd9"
    )


def measure(size, source, cache, warm):
    config = CONFIG + "files {\n    view = grid\n}\n"
    env = {"XDG_CACHE_HOME": str(cache)}

    with files_session(size=size, start_path=source, config=config, app_env=env) as (
        display,
        app,
        _,
        _,
    ):
        start = (counters(app.pid).cpu_ns, counters(display.wm.pid).cpu_ns)
        fill, samples = thumbnail_fill(app)
        assert len(samples) == COUNT and all(hit == warm for hit, _ in samples), samples
        cpu = (
            counters(app.pid).cpu_ns - start[0],
            counters(display.wm.pid).cpu_ns - start[1],
        )
        line(app.stderr, b"files-thumbnails-flushed")
        line(app.stderr, rb"files-idle timers=0\b")
        image = display.frame().data
        idle = counters(app.pid).voluntary_switches
        time.sleep(IDLE_SECONDS)
        wakes = (counters(app.pid).voluntary_switches - idle) / IDLE_SECONDS
        decode = quantiles([round(ns / 1e6, 3) for _, ns in samples])
        report = {
            "size": size,
            "cache": "warm" if warm else "cold",
            "tiles": len(samples),
            "presented_fill_ms": round(fill / 1e6, 3),
            "worker_tile_ms_p50_p99": decode,
            "client_cpu_ms": round(cpu[0] / 1e6, 3),
            "wm_cpu_ms": round(cpu[1] / 1e6, 3),
            "gpu_ms": 0,
            "client_pss_kib": pss(app.pid),
            "idle_switches_per_sec": wakes,
        }

    return image, report


def thumbnail_bench():
    with TemporaryDirectory(prefix="files-thumb-bench-") as directory:
        root = Path(directory)
        source = root / "photos"
        source.mkdir()
        png = PNG.read_bytes()
        jpeg = flat_jpeg(6000, 4000)

        for index in range(COUNT):
            image, extension = (png, "png") if index % 2 == 0 else (jpeg, "jpg")
            (source / f"tile-{index:03d}.{extension}").write_bytes(image)

        for size in SIZES:
            cache = root / size
            cold, cold_report = measure(size, source, cache, False)
            warm, warm_report = measure(size, source, cache, True)
            assert cold == warm, size

            for report in (cold_report, warm_report):
                print(json.dumps(report), flush=True)
