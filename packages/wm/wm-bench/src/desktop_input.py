"""Input to simulated KMS presentation on a private fixed-refresh output."""

import os
import subprocess as sp
from bisect import bisect_left, bisect_right
from unittest.mock import patch

import bench_session as bench
from bench_drag import PointerClient
from desktop_core import events


def input_frames(count, mode):
    """Keep each input, response commit and simulated flip in one serial span."""
    cursor = mode == "cursor"
    environment = {
        "WM_BENCH_KMS_FAKE": "clock",
        "WM_BENCH_DAMAGE": "cell",
        "WM_BENCH_CONTENT": "terminal",
    }

    with patch.dict(os.environ, environment), bench.session(trace=count + bench.WARMUP) as session:
        command = [session.bench, "surface", f"{mode}-frames"]

        if not cursor:
            command.append("fullscreen")

        client = session.process(command, stdout=sp.PIPE)
        entered = False

        while (event := bench.receive(client)) != "shown":
            entered |= event == "pointer-enter"

        if mode != "key":
            pointer = PointerClient(session)
            width, height = map(int, bench.SIZE.split("x"))
            x, y = width // 2, height // 2

            if not entered:
                pointer.command(f"move {x} {y}")
                bench.receive(client, "pointer-enter")

        starts = []
        responses = []

        for index in session.trials(count):
            if cursor:
                start = pointer.command(f"move {x + 1 + index % 2} {y}")
            elif mode == "click":
                start = pointer.command("button left down")
            else:
                start = session.send("a")

            starts.append(start)

            if not cursor:
                stamps = dict(bench.receive(client).split() for _ in range(3))
                received, commit, callback = (
                    int(stamps[name]) for name in ("received", "commit", "callback")
                )

                if not start <= received <= commit <= callback:
                    raise ValueError(f"{mode}: input response timestamps out of order")

                responses.append((received, commit, callback))

            bench.receive(client, "shown")

            if mode == "click":
                pointer.command("button left up")

        end = bench.CLOCK()
        trace = list(events(session))

    starts = starts[bench.WARMUP :]
    flips = presentation_spans(trace, starts + [end], cursor)
    elapsed = [flip - start for start, flip in zip(starts, flips, strict=True)]

    if cursor:
        return {"Pointer motion to cursor flip": elapsed}

    receipts, commits, callbacks = zip(*responses[bench.WARMUP :])

    if any(
        not commit <= flip <= callback for commit, flip, callback in zip(commits, flips, callbacks)
    ):
        raise ValueError(f"{mode}: flip is outside commit-to-callback span")

    label = mode.capitalize()

    return {
        f"{label} to client flip": elapsed,
        f"{label} to response commit": [
            commit - start for start, commit in zip(starts, commits, strict=True)
        ],
        f"{label} response commit to flip": [
            flip - commit for commit, flip in zip(commits, flips, strict=True)
        ],
        f"{label} delivery before response": [
            receipt - start for start, receipt in zip(starts, receipts, strict=True)
        ],
    }


def presentation_spans(trace, boundaries, cursor):
    flips = []
    positions = []
    previous_position = None

    for stamp, name, argument in trace:
        if name == "kms-cursor-x":
            position = int(argument)
        elif name == "kms":
            cursor_plane = argument.partition(" cursor#")[2]
            coordinate = cursor_plane.partition("CRTC_X=")[2]

            if not coordinate:
                continue

            position = int(coordinate.split(",")[0])
        elif name == "present_kernel_ns":
            flips.append(int(argument))
            continue
        else:
            continue

        if position != previous_position:
            positions.append(stamp)
            previous_position = position

    matched = flips[bisect_left(flips, boundaries[0]) : bisect_left(flips, boundaries[-1])]
    spans = zip(boundaries, matched, boundaries[1:])

    if len(matched) != len(boundaries) - 1 or any(
        not start <= flip < end for start, flip, end in spans
    ):
        kind = "cursor" if cursor else "client"
        raise ValueError(f"expected one {kind} flip per measured span")

    for start, flip in zip(boundaries, matched):
        # Fake DRM timestamps truncate to whole microseconds.
        if cursor and bisect_right(positions, flip + 999) - bisect_left(positions, start) != 1:
            raise ValueError("cursor flip lacked a matching cursor-plane position change")

    return matched


def key_to_flip(count):
    return input_frames(count, "key")


def click_to_flip(count):
    return input_frames(count, "click")


def cursor_to_flip(count):
    return input_frames(count, "cursor")


FLIP_WORKLOADS = (key_to_flip, cursor_to_flip, click_to_flip)
