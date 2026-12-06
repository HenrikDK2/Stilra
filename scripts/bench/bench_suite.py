"""Scenario selection and small dedicated workloads for Stage 2."""

import os
from pathlib import Path
from shutil import which
import subprocess as sp
import tempfile
import time
from unittest.mock import patch

import bench_session as bench
from bench_color import COLOR_WORKLOADS
from bench_idle import desktop_idle, idle, short_idle, xwayland_idle
from desktop import drag_over_tile, keys, motion, motion_delivery, resize
from desktop_commit import client_frames, client_frames_scaled, commit_frames
from desktop_component_frames import COMPONENT_SCENARIOS, component_workloads
from desktop_core import events
from desktop_game import game_fixed_input
from desktop_zero_copy import game_latency
from bench_xwayland import xwayland, xwayland_cadence
from bench_churn import churn
from bench_energy import blink, cursor, typing, video
from bench_energy_idle import idle_desktop, idle_slideshow

MINIMAL_SAMPLES = 8
STARTUP_SAMPLES = 4
NARROW = "1920x1080"
WIDE = "5120x1440"
AREA_ALIASES = {"blur": "effects", "icc": "color"}
EXTERNAL_AREAS = ("swipe", "files", "panel")
AREAS = (
    "game",
    "input",
    "compose",
    "video",
    "resize",
    "effects",
    "capture",
    "color",
    "startup",
    "idle",
    "xwayland",
    "components",
    "churn",
    "energy",
    "energy-idle",
    *EXTERNAL_AREAS,
)

DEFAULT_GAME_ROWS = {
    "Fixed game commit->flip (CPU load)",
    "Fixed game flip interval (CPU load)",
    "Fixed game virtual key->flip (CPU load)",
}
DEFAULT_GAME_ROWS.update(
    f"Fixed game {operation} (GPU DMA-BUF){load}"
    for operation in ("virtual key->flip", "commit->flip", "flip interval")
    for load in ("", " (CPU load)")
)


def area_name(name):
    return AREA_ALIASES.get(name, name)


def area_arguments(parser):
    parser.add_argument("--area", type=area_name, choices=AREAS)
    parser.add_argument("--full", action="store_true", help="use the expanded workloads")
    parser.add_argument("--list-areas", action="version", version=" ".join((*AREAS, *AREA_ALIASES)))


def game(count):
    return game_latency(count, direct=True, kms=True)


def game_loaded(count):
    return game_latency(count, direct=True, kms=True, load=True)


def game_fixed(count):
    return game_latency(count, direct=True, kms="clock")


def game_fixed_loaded(count):
    return game_latency(count, direct=True, kms="clock", load=True)


def game_input_idle(count):
    return game_fixed_input(count, load=False)


def game_input_cell(count):
    return game_fixed_input(count, load=False, damage="cell")


def game_input_cell_loaded(count):
    return game_fixed_input(count, damage="cell")


def game_fixed_mapped_loaded(count):
    return game_latency(count, direct=True, kms="clock", load=True, mapped=True)


def game_input_mapped_loaded(count):
    return game_fixed_input(count, mapped=True)


def game_gpu_idle(count):
    return game_fixed_input(count, load=False, gpu=True)


def game_gpu_loaded(count):
    return game_fixed_input(count, gpu=True)


GPU_GAME_WORKLOADS = (game_gpu_idle, game_gpu_loaded)
GAME_DIAGNOSTICS = (game_fixed_mapped_loaded, game_input_mapped_loaded, *GPU_GAME_WORKLOADS)


def workloads(renderer):
    yield idle, "off"
    yield client_frames, "off"
    yield client_frames, "on"
    yield client_frames_scaled, "off"
    yield drag_over_tile, "on"

    if renderer == "software":
        yield keys, "off"
        yield resize, "off"
        yield resize, "on"
        yield game, "off"
        yield game_loaded, "off"

    yield game_fixed, "off"
    yield game_fixed_loaded, "off"
    yield game_fixed_input, "off"
    yield game_input_idle, "off"
    yield game_input_cell, "off"
    yield game_input_cell_loaded, "off"


def cold_start(_count):
    """Time fresh compositor processes through their first headless frame."""
    samples = []

    for _ in range(STARTUP_SAMPLES):
        with bench.session(trace=True) as session:
            trace = events(session)
            first = next(stamp for stamp, name, _ in trace if name == "frame")
            samples.append(first - session.started_ns)

    return {"Cold first frame": samples}


def startup_timeline(count):
    """Split fresh process startup at socket readiness and the first client callback."""
    results = {}

    def sample(cache):
        with bench.session(trace=True, cache=cache) as session:
            client = session.process([session.bench, "surface", "ready-keys"], stdout=sp.PIPE)
            bench.receive(client, "shown")
            callback = bench.CLOCK() - session.started_ns
            trace = events(session)
            first = next(stamp for stamp, name, _ in trace if name == "frame")

            return session.startup_ns, first - session.started_ns, callback

    stages = ("socket ready", "first compositor frame", "first client callback")

    with tempfile.TemporaryDirectory(prefix="wm-startup-cache-") as directory:
        cache = Path(directory)
        sample(cache)

        for mode, directory in (("Cold", None), ("Warm", cache)):
            for _ in range(count):
                for stage, duration in zip(stages, sample(directory), strict=True):
                    results.setdefault(f"{mode} startup to {stage}", []).append(duration)

    return results


def capture_copy(count, kind="shm"):
    """Time the compositor copy for full-output SHM sharing."""
    with patch.dict(os.environ, {"WM_BENCH_CONTENT": "photo", "WM_BENCH_DAMAGE": "full"}):
        with bench.session(trace=count + bench.WARMUP) as session:
            session.surface(animate=True)
            helper = session.bench.parent / "examples/flow-client"
            command = [helper, f"capture-{kind}", "-"]

            if kind == "window":
                command.append("")

            client = session.process(
                command,
                stdin=sp.PIPE,
                stderr=sp.STDOUT,
                stdout=sp.PIPE,
            )
            ready = bench.receive(client)

            if not ready.startswith("capture ready "):
                raise ValueError(f"capture setup failed: {ready}")

            for _ in session.trials(count):
                client.stdin.write(b"f\n")
                client.stdin.flush()
                bench.receive(client, "capture requested")
                delivery = bench.receive(client)

                if not delivery.startswith("captured "):
                    raise ValueError(f"capture failed: {delivery}")

            samples = [
                int(arg.split("copy-ns=", 1)[1].split()[0])
                for _, name, arg in events(session)
                if name == "capture-frame"
            ]

    operation = "Output share copy" if kind == "shm" else f"Share copy ({kind})"

    return {operation: samples[bench.WARMUP :]}


def capture_sealed(count):
    return capture_copy(count, kind="sealed")


def capture_window(count):
    return capture_copy(count, kind="window")


def compose_cpu(count):
    latency, cpu = commit_frames(count, measure_cpu=True)
    return {"Client commit/frame": latency, "Compose CPU/frame": [cpu]}


def video_scaled(count):
    config = Path(os.environ["WM_BENCH_CONFIG"])
    config.write_text(config.read_text() + "output {\n scale = 1.5\n}\n")
    latency, cpu = commit_frames(count, measure_cpu=True)

    return {"Client commit/frame (scale 1.5)": latency, "Scaled compose CPU/frame": [cpu]}


def mixed_xwayland(count):
    result = xwayland(count, count, 1, count, 2, bench.SIZE, raw=True)
    return {
        "Xwayland key": result["x_key"],
        "Xwayland focus/frame": result["mixed_focus_frame"],
        "Xwayland map/frame": result["map_frame"],
        "Xwayland cold connect/frame": result["cold_connect_frame"],
        "Xwayland configure": result["configure"],
        "Xwayland property/configure CPU/event": result["property_configure_cpu"],
    }


def workload_area(scenario, effects):
    if scenario.__name__.startswith("game"):
        return "game"

    return {
        idle: "idle",
        client_frames: "effects" if effects == "on" else "compose",
        client_frames_scaled: "compose",
        drag_over_tile: "effects",
        keys: "input",
        resize: "resize",
    }[scenario]


def scenario_names(area=None):
    if area == "components":
        return COMPONENT_SCENARIOS

    if area == "color":
        return sorted(scenario.__name__ for scenario in COLOR_WORKLOADS)

    if area == "energy-idle":
        return ["idle_desktop", "idle_slideshow"]

    scenarios = list(workloads("software"))
    scenarios.extend((scenario, "off") for scenario in GAME_DIAGNOSTICS)

    return sorted(
        (set(COMPONENT_SCENARIOS) | set(scenario_names("energy-idle")) if area is None else set())
        | {
            scenario.__name__
            for scenario, effects in scenarios
            if area is None or workload_area(scenario, effects) == area
        }
    )


def area_accepts_selection(area, names):
    return area in ("game", "color", "components", "energy-idle") and set(names).issubset(
        scenario_names(area)
    )


def selected_workloads(size, renderer, full, area, only):
    if area == "components":
        yield from component_workloads(only)

        return

    if area == "game" and not only and Path("/dev/dri/renderD128").exists():
        for scenario in GPU_GAME_WORKLOADS:
            yield scenario, "off", "game"

        if not full:
            return

    if area == "xwayland":
        yield mixed_xwayland, "off", area
        yield xwayland_idle, "off", area

        if which("vkcube"):
            yield xwayland_cadence, "off", area

        return

    if area == "idle":
        yield desktop_idle, "off", area
        return

    if area == "color" or (area is None and only):
        for scenario in COLOR_WORKLOADS:
            if not only or scenario.__name__ in only:
                yield scenario, "off", "color"

        if area == "color":
            return

    if area == "churn":
        if size == NARROW:
            yield churn, "off", area

        return

    if area == "energy":
        for scenario in (short_idle, cursor, blink, video, typing):
            yield scenario, "off", area

        return

    if area == "energy-idle":
        if size == NARROW and (not only or "idle_desktop" in only):
            yield idle_desktop, "off", area

        if not only or "idle_slideshow" in only:
            yield idle_slideshow, "off", area

        return

    if area == "video":
        yield video_scaled, "off", area
        yield compose_cpu, "off", area
        yield compose_cpu, "on", area
        yield short_idle, "off", area
        return

    if area == "startup":
        from bench_startup import app_startup, panel_startup
        from bench_startup_desktop import desktop_startup

        for scenario in (cold_start, startup_timeline, desktop_startup, app_startup, panel_startup):
            if not only or scenario.__name__ in only:
                yield scenario, "off", area
        return

    if area == "input":
        yield keys, "off", area
        yield motion_delivery, "off", area
        yield short_idle, "off", area
        return

    if area == "resize":
        yield resize, "off", area
        yield resize, "on", area
        return

    if only and area in (None, "game"):
        for scenario in GAME_DIAGNOSTICS:
            if scenario.__name__ in only:
                yield scenario, "off", "game"

    if only or full:
        for scenario, effects in workloads(renderer):
            owner = workload_area(scenario, effects)

            if not only and scenario is client_frames and (size == WIDE or renderer == "software"):
                scenario = compose_cpu

            if (not only or scenario.__name__ in only) and (not area or owner == area):
                yield scenario, effects, owner

        if only:
            return

    if area == "effects" and not full:
        yield drag_over_tile, "on", "effects"
        yield short_idle, "on", "effects"

    if renderer == "vulkan":
        if size == WIDE and area == "compose" and not full:
            yield compose_cpu, "off", "compose"

        return

    rows = [(compose_cpu, "off", "compose")]

    if size == WIDE:
        rows.extend([(game_fixed_loaded, "off", "game"), (game_fixed_input, "off", "game")])

    if full or size == WIDE:
        rows.append((capture_copy, "off", "capture"))

    if size == NARROW:
        rows.extend(
            [
                (keys, "off", "input"),
                (motion, "off", "input"),
                (cold_start, "off", "startup"),
                (short_idle, "off", "idle"),
            ]
        )

    if full and area == "capture":
        rows.extend([(capture_sealed, "off", "capture"), (capture_window, "off", "capture")])

    if full and size == WIDE:
        rows.append((cold_start, "off", "startup"))

    if area == "effects":
        rows.append((compose_cpu, "on", "effects"))

    legacy = {game_fixed_loaded, game_fixed_input, keys, short_idle}

    for scenario, effects, owner in rows:
        if full and (scenario in legacy or scenario is compose_cpu):
            continue

        if area is None or owner == area:
            yield scenario, effects, owner
