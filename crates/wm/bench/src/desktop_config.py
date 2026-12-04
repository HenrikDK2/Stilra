"""Config reload and autostart latency workloads."""

import os
from pathlib import Path
from typing import NamedTuple

from bench_session import CLOCK, WARMUP, receive, session
from desktop_core import events, scenario


class ConfigSaves(NamedTuple):
    """Config writes: latency per save, the trace, and the stamp of each `config ok`."""

    samples: list
    trace: list
    applied: list


def saves(n, autostart=False):
    """Replace the config file n + WARMUP times; time each until the compositor acknowledges."""
    path = Path(os.environ["WM_BENCH_CONFIG"])
    base = path.read_text()

    with session(trace=True, messages=True) as s:
        s.surface()
        starts = []

        for index in range(n + WARMUP):
            text = base + f"gaps {{\n outer = {index % 2}\n}}\n"

            if autostart:
                text += f'app bench{index} {{\n start = /bin/sh -c "echo started >&2"\n}}\n'

            staged = path.with_suffix(".new")
            staged.write_text(text)
            starts.append(CLOCK())
            staged.replace(path)
            receive(s.wm, "config ok")

            if autostart:
                receive(s.wm, "started")

        trace = list(events(s))

    applied = [stamp for stamp, name, arg in trace if (name, arg) == ("config", "ok")]

    if len(applied) != len(starts):
        raise ValueError("config acknowledgement count")

    samples = [end - start for start, end in zip(starts, applied)][WARMUP:]

    return ConfigSaves(samples, trace, applied)


@scenario
def reload_config(n):
    return {"Config reload": saves(n).samples}


@scenario
def autostart(n):
    run = saves(n, autostart=True)
    launched = [stamp for stamp, name, _ in run.trace if name == "autostart"]
    samples = [end - start for start, end in zip(run.applied, launched, strict=True)]

    return {"Autostart": samples[WARMUP:]}
