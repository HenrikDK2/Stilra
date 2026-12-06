"""Private headless workloads for the desktop cost ranking: input, pointer and window events."""

import subprocess as sp
import time

import bench_session as bench
from bench_drag import MOTION_PERIOD_SECONDS, PointerClient, grab_target, sweep
from bench_session import CLOCK, WARMUP, receive, session
from desktop_core import (  # Re-exported for scripts/bench/bench*.
    EFFECTS,
    events,
    first_event_stamp,
    frames,
    hdr_scenario,
    measure,
    scenario,
)


@scenario
def keys(n):
    with session() as s:
        client = s.process([s.bench, "surface", "keys"], stdout=sp.PIPE)
        receive(client, "enter")
        samples = []

        for _ in s.trials(n):
            sent = s.send("a")
            event, timestamp = receive(client).split()

            if event != "key":
                raise ValueError(event)

            samples.append(int(timestamp) - sent)

        s.finish()

    return {"Key press": samples[WARMUP:]}


def pointer(n, button=None, grab_scenario=None):
    """Pointer motion spans; with a held button, the span ends at the next frame."""
    with session(trace=True) as s:
        x, y = grab_target(s, bench.SIZE, grab_scenario)
        client = PointerClient(s)

        if button:
            client.command(f"drag {button} {x} {y}")

        spans = []
        width = int(bench.SIZE.split("x")[0])

        for _, position in zip(s.trials(n), sweep(x + 1, width, n + WARMUP)):
            # One motion per frame period, like a mouse.
            time.sleep(MOTION_PERIOD_SECONDS)
            start = client.command(f"move {position} {y}")
            spans.append((start, CLOCK()))

        if button:
            # Let the last motion's frame happen before the session ends.
            s.mark("idle-gap")
            time.sleep(MOTION_PERIOD_SECONDS * 4)
            client.command(f"button {button} up")

        trace = list(events(s))

    if button:
        # The first frame after the motion, however late it lands.
        return [
            first_event_stamp(trace, "frame", start, float("inf"), include_high=True) - start
            for start, _ in spans[WARMUP:]
        ]

    return [end - start for start, end in spans[WARMUP:]]


@scenario
def motion(n):
    return {"Pointer motion": pointer(n)}


def motion_delivery(n):
    with session() as s:
        target = s.process([s.bench, "surface", "ready-motion"], stdout=sp.PIPE)
        entered = False

        while (event := receive(target)) != "shown":
            entered |= event == "pointer-enter"

        pointer = PointerClient(s)
        width, height = map(int, bench.SIZE.split("x"))
        x, y = width // 2, height // 2
        # Enter the tile before timing motions within it.
        pointer.command(f"move {x} {y}")

        if not entered:
            receive(target, "pointer-enter")

        spans = []

        for index in s.trials(n):
            sent = pointer.command(f"move {x + 1 + index % 2} {y}")

            while True:
                event, timestamp = receive(target).split()

                if event != "motion":
                    raise ValueError(event)

                if int(timestamp) >= sent:
                    spans.append(int(timestamp) - sent)
                    break

        s.finish()

    return {"Pointer motion delivery": spans[WARMUP:]}


@scenario
def drag(n):
    return {"Float drag": pointer(n, "left")}


@scenario
def drag_over_tile(n):
    return {"Float drag over tile": pointer(n, "left", "drag-over-tile")}


@scenario
def resize(n):
    with session(trace=True) as s:
        width, height = map(int, bench.SIZE.split("x"))
        x, y = width // 2, height // 2
        env = dict(s.env)
        env.setdefault("WM_BENCH_CONTENT", "browser")
        surface = s.process([s.bench, "surface", "resize-frames"], env=env, stdout=sp.PIPE)
        pointer_client = PointerClient(s)
        receive(surface, "shown")
        pointer_client.command(f"drag right {x} {y}")
        starts = []

        # Wait for the resized buffer before sending the next motion or quitting.
        for _, position in zip(s.trials(n), sweep(x - 8, width, n + WARMUP)):
            starts.append(pointer_client.command(f"move {position} {y}"))
            receive(surface, "shown")

        end = pointer_client.command("button right up")
        trace = list(events(s))

    return {"Float resize": frames(trace, starts, end)}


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
        starts = []

        for index in range(n + WARMUP):
            client, key = (second, "Super+2") if index % 2 else (first, "Super+1")
            start = s.send(key)
            receive(client, "enter")
            starts.append(start)

        trace = list(events(s))

    return {"Workspace switch": frames(trace, starts)}


@scenario
def lifecycle(n):
    with session(trace=True) as s:
        anchor = s.surface()
        map_done, unmap_starts = [], []

        for _ in range(n + WARMUP):
            client = s.surface()
            receive(anchor, "leave")
            unmap_starts.append(CLOCK())
            client.terminate()
            client.wait(timeout=bench.TIMEOUT)
            receive(anchor, "enter")
            map_done.append(CLOCK())

        trace = list(events(s))

    mapped, unmapped = [], []

    for index in range(WARMUP, len(map_done)):
        unmap_start = unmap_starts[index]
        map_begin = first_event_stamp(trace, "map", map_done[index - 1], unmap_start)
        map_frame = first_event_stamp(trace, "frame", map_begin, unmap_start)
        unmap_frame = first_event_stamp(
            trace, "frame", unmap_start, map_done[index], include_high=True
        )
        mapped.append(map_frame - map_begin)
        unmapped.append(unmap_frame - unmap_start)

    return {"Window map": mapped, "Window unmap": unmapped}


# Importing these modules registers their scenarios after the ones above.
from desktop_config import autostart, reload_config
from desktop_commit import (
    client_frames,
    client_frames_hdr_pq,
    client_frames_hdr_sdr,
    commit_frames,
)
from desktop_wallpaper import wallpaper
